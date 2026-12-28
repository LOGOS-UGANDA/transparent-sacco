//! Private two-person approval. Only the separate local publication step consumes it.
pub mod publication;
use super::{
    calculate, prefix, recovery, verify, AccountId, Current, Entry, Error, Head, Ledger, Record,
    RepaymentEntry, Review, State,
};
use crate::{
    codec::encode,
    is_approver,
    transition::register::{anchor_id, digest},
    DepositType,
};

/// Private review evidence from the trusted host. The reviewer must compare
/// statements both ways and check for linked accounts and indirect disclosure.
/// The program cannot establish those off-ledger facts by itself.
#[derive(Clone, PartialEq, Eq, borsh::BorshSerialize, borsh::BorshDeserialize)]
pub struct Evidence {
    pub network: Head,
    pub policy: u32,
    pub reconciled_statements: Head,
    pub disclosure_review: Head,
    pub statements_matched: bool,
    pub safe_to_disclose: bool,
    pub distinct_people_verified: bool,
    pub unresolved_disputes: bool,
    /// Fresh host-generated randomness retained privately with the evidence.
    pub salt: Head,
}

/// Implement on the trusted ledger host. Only verified signatures over the
/// specified message qualify. General account authorization is insufficient.
pub trait ApprovalLedger: Ledger {
    fn evidence(&self, checkpoint: Head, reviewer: AccountId) -> Option<Evidence>;
    fn signed_by(&self, signer: AccountId, message: Head) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, borsh::BorshSerialize, borsh::BorshDeserialize)]
pub struct Participants {
    pub preparer: AccountId,
    pub reviewer: AccountId,
}

/// Private signing preview. No receipt identifiers, member details or secret
/// keys are required for the signature checks. Never publish this structure.
#[derive(Clone, PartialEq, Eq, borsh::BorshSerialize, borsh::BorshDeserialize)]
pub struct Report {
    pub sacco: AccountId,
    pub participants: Participants,
    pub month: String,
    pub version: u64,
    pub next_report: u64,
    pub opening: u128,
    pub increase: u128,
    pub closing: u128,
    pub evidence: Evidence,
    // Commits to program, SACCO, register, prior report, version, cutoffs,
    // ordered history fingerprints and the preparer. Stable across recovery.
    checkpoint: Head,
}

impl Report {
    #[must_use]
    pub fn binding(&self) -> Head {
        digest(&encode(&(b"sacco/savings/report/v1", self)))
    }

    #[must_use]
    pub fn preparer_message(&self) -> Head {
        digest(&encode(&(b"sacco/savings/prepare/v1", self.binding())))
    }

    #[must_use]
    pub fn reviewer_message(&self) -> Head {
        digest(&encode(&(b"sacco/savings/review/v1", self.binding())))
    }
}

struct Checked {
    current: Current,
    head: Head,
    state: State,
    prior_approval: Option<Head>,
    report: Report,
}

fn checked(
    ledger: &impl ApprovalLedger,
    participants: Participants,
    version: u64,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<Checked, Error> {
    let Participants { preparer, reviewer } = participants;
    let current = Current::read(ledger, preparer)?;
    let (head, state, prior_approval) = recovery::load(ledger, &current)?;
    if state.active != Some(preparer) || state.version != version {
        return Err(Error::InvalidCheckpoint);
    }
    let scope = current.scope;
    if [
        preparer,
        scope.sacco,
        scope.register,
        anchor_id(scope.program, scope.sacco),
    ]
    .contains(&reviewer)
        || !is_approver(&current.public, &reviewer)
        || current.public.supervisory_committee.contains(&preparer)
        || current.public.supervisory_committee.contains(&reviewer)
    {
        return Err(Error::Unauthorized);
    }
    verify(&current.book, deposits, repayments)?;
    let (frozen, paid) = prefix(&state.snapshot, deposits, repayments)?;
    let Review::Candidate { increase, closing } =
        calculate(&state.snapshot, state.opening, frozen, paid)?
    else {
        return Err(Error::NotEligible);
    };
    if frozen.iter().any(|row| {
        let payment = &row.request.payment;
        payment.deposit_type == DepositType::Savings
            && row.category_number > state.opening.through
            && payment.recorded_by == reviewer
    }) {
        return Err(Error::Unauthorized);
    }

    let checkpoint = Record::pack(&state)?.head();
    let evidence = ledger
        .evidence(checkpoint, reviewer)
        .ok_or(Error::NotEligible)?;
    if evidence.policy != 1
        || evidence.network == [0; 32]
        || evidence.reconciled_statements == [0; 32]
        || evidence.disclosure_review == [0; 32]
        || !evidence.statements_matched
        || !evidence.safe_to_disclose
        || evidence.salt == [0; 32]
        || !evidence.distinct_people_verified
        || evidence.unresolved_disputes
    {
        return Err(Error::NotEligible);
    }
    let report = Report {
        sacco: scope.sacco,
        participants,
        month: state.month.clone(),
        version,
        next_report: state.report.checked_add(1).ok_or(Error::Overflow)?,
        opening: state.opening.reported,
        increase,
        closing,
        evidence,
        checkpoint,
    };
    Ok(Checked {
        current,
        head,
        state,
        prior_approval,
        report,
    })
}

/// Reconstruct the private successor for a previously approved checkpoint.
/// This pure calculation neither verifies signatures nor grants permission to
/// write. A mixed transaction must authenticate both participants and bind
/// the checked input state to the actual private and public shards.
pub fn approved_successor(
    ledger: &impl ApprovalLedger,
    report: &Report,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<Record, Error> {
    let result = checked(
        ledger,
        report.participants,
        report.version,
        deposits,
        repayments,
    )?;
    if result.report != *report || result.prior_approval != Some(report.binding()) {
        return Err(Error::InvalidCheckpoint);
    }
    successor(result.state, report)
}

fn successor(mut state: State, report: &Report) -> Result<Record, Error> {
    state.opening.through = state.snapshot.counts[0];
    state.opening.reported = report.closing;
    state.report = report.next_report;
    state.active = None;
    state.last_hold = None;
    Record::pack(&state)
}

/// Both parties independently reconstruct the preview before signing it.
pub fn preview(
    ledger: &impl ApprovalLedger,
    participants: Participants,
    version: u64,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<Report, Error> {
    let checked = checked(ledger, participants, version, deposits, repayments)?;
    if checked.prior_approval.is_some() {
        return Err(Error::InvalidCheckpoint);
    }
    Ok(checked.report)
}

fn verify_signed(
    ledger: &impl ApprovalLedger,
    report: &Report,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<Checked, Error> {
    let current = checked(
        ledger,
        report.participants,
        report.version,
        deposits,
        repayments,
    )?;
    if &current.report != report {
        return Err(Error::InvalidCheckpoint);
    }
    let Participants { preparer, reviewer } = report.participants;
    if !ledger.signed_by(preparer, report.preparer_message())
        || !ledger.signed_by(reviewer, report.reviewer_message())
    {
        return Err(Error::Unauthorized);
    }
    Ok(current)
}

/// Save one joint approval in the private checkpoint. No balance or receipt
/// cutoff moves. A lost response can be resolved with confirm_approval.
pub fn approve(
    ledger: &mut impl ApprovalLedger,
    report: &Report,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<(), Error> {
    let current = verify_signed(ledger, report, deposits, repayments)?;
    if current.prior_approval.is_some() {
        return Err(Error::InvalidCheckpoint);
    }
    ledger.commit_checkpoint(
        current.head,
        Record::approved(current.state, report.binding())?,
    )
}

/// Always recheck current roles, evidence, receipts, signatures and the saved
/// binding. A previous success alone never authorizes a later operation.
pub fn confirm_approval(
    ledger: &impl ApprovalLedger,
    report: &Report,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<(), Error> {
    confirmed(ledger, report, deposits, repayments).map(|_| ())
}

fn confirmed(
    ledger: &impl ApprovalLedger,
    report: &Report,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<Checked, Error> {
    let current = verify_signed(ledger, report, deposits, repayments)?;
    if current.prior_approval != Some(report.binding()) {
        return Err(Error::InvalidCheckpoint);
    }
    Ok(current)
}
