//! Local, exclusive-memory simulation only. No transaction or wallet submission.
//! An on-disk or LEZ host needs its own atomic settlement mechanism.
use super::super::Scope;
use super::{
    confirmed, digest, encode, AccountId, ApprovalLedger, Entry, Error, Head, RepaymentEntry,
    Report,
};
use crate::{
    is_valid_period_label,
    transition::{register::Register, sacco::GROUPED},
    Sacco,
};
use std::collections::BTreeMap;

/// The entire public payload. Its opaque binding includes private randomness.
/// No private register address, history, review version or receipt count.
#[derive(Clone, PartialEq, Eq, borsh::BorshSerialize)]
pub struct Release {
    pub sacco: AccountId,
    pub number: u64,
    pub previous: Option<AccountId>,
    pub month: String,
    pub policy: u32,
    pub increase: u128,
    pub closing: u128,
    pub approval: Head,
}

#[must_use]
pub fn report_id(program: AccountId, sacco: AccountId, number: u64) -> AccountId {
    let seed = digest(&encode(&(b"sacco/savings/release/v1", sacco, number)));
    AccountId::for_public_pda(&program, &nssa_core::program::PdaSeed::new(seed))
}

/// Private local host state. Start only from a trusted, reconciled opening,
/// never to replace a missing journal. Only individual releases are public.
#[derive(Clone, PartialEq, Eq)]
pub struct Journal {
    scope: Scope,
    network: Head,
    number: u64,
    month: String,
    total: u128,
    settled_version: u64,
    releases: BTreeMap<AccountId, Release>,
}

impl Journal {
    pub fn activate(
        scope: Scope,
        network: Head,
        number: u64,
        month: Option<&str>,
        total: u128,
    ) -> Result<Self, Error> {
        if network == [0; 32]
            || (number == 0) != month.is_none()
            || (number == 0) != (total == 0)
            || month.is_some_and(|m| !is_valid_period_label(m))
        {
            return Err(Error::InvalidOpening);
        }
        Ok(Self {
            scope,
            network,
            number,
            month: month.unwrap_or_default().into(),
            total,
            settled_version: 0,
            releases: BTreeMap::new(),
        })
    }

    #[must_use]
    pub fn public_shard(&self, sacco: &Sacco) -> Vec<u8> {
        [GROUPED, encode(sacco).as_slice()].concat()
    }

    #[must_use]
    pub fn settled_version(&self) -> u64 {
        self.settled_version
    }

    #[must_use]
    pub fn lookup(&self, id: AccountId) -> Option<&Release> {
        self.releases.get(&id)
    }
}

/// Borrow the same finalized state used by Ledger. A host must keep the
/// exclusive snapshot for the entire call, including authorization checks.
/// There are no I/O callbacks between the first and last write.
pub struct Targets<'a> {
    pub public: &'a mut Sacco,
    pub number: &'a mut u64,
    pub journal: &'a mut Journal,
    pub head: &'a mut Head,
    pub record: &'a mut Vec<u8>,
    pub book: &'a Register,
}

pub trait PublicationLedger: ApprovalLedger {
    fn journal(&self) -> &Journal;
    fn targets(&mut self) -> Result<Targets<'_>, Error>;
}

/// A successful retry returns the existing public record without writing.
/// A new release requires the exact approved result, never a supplied cutoff.
pub fn publish(
    ledger: &mut impl PublicationLedger,
    report: &Report,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<Release, Error> {
    let scope = ledger.scope();
    let journal = ledger.journal();
    if journal.scope != scope
        || report.sacco != scope.sacco
        || journal.network != report.evidence.network
        || ledger.report_number() != journal.number
        || ledger.settled_version() != journal.settled_version
    {
        return Err(Error::InvalidBinding);
    }
    let id = report_id(scope.program, scope.sacco, report.next_report);
    if let Some(existing) = journal.lookup(id) {
        return if existing.approval == report.binding() {
            Ok(existing.clone())
        } else {
            Err(Error::InvalidCheckpoint)
        };
    }

    let checked = confirmed(ledger, report, deposits, repayments)?;
    let current = checked.current;
    if ledger.shard(scope.sacco) != journal.public_shard(&current.public)
        || current.report != journal.number
        || current.reported != journal.total
        || report.month <= journal.month
        || ledger.scheduled_month() != Some(&report.month)
        || current
            .public
            .period_labels
            .iter()
            .any(|m| m >= &report.month)
    {
        return Err(Error::InvalidOpening);
    }

    // Stage both sides before borrowing any writable target. Keep the live
    // register intact, even when it has grown since the approved freeze.
    let private = super::successor(checked.state, report)?;
    let head = private.head();
    let bytes = private.bytes().to_vec();

    let closing = journal
        .total
        .checked_add(report.increase)
        .ok_or(Error::Overflow)?;
    if report.increase == 0
        || closing != report.closing
        || journal.number.checked_add(1) != Some(report.next_report)
    {
        return Err(Error::InvalidOpening);
    }
    let release = Release {
        sacco: scope.sacco,
        number: report.next_report,
        previous: (journal.number > 0)
            .then(|| report_id(scope.program, scope.sacco, journal.number)),
        month: report.month.clone(),
        policy: report.evidence.policy,
        increase: report.increase,
        closing,
        approval: report.binding(),
    };
    let expected = journal.clone();
    let mut next = expected.clone();
    next.number = release.number;
    next.month.clone_from(&release.month);
    next.total = closing;
    next.settled_version = report.version;
    next.releases.insert(id, release.clone());

    let targets = ledger.targets()?;
    if *targets.head != checked.head
        || digest(targets.record) != checked.head
        || *targets.public != current.public
        || *targets.number != current.report
        || *targets.journal != expected
        || *targets.book != current.book
    {
        return Err(Error::InvalidCheckpoint);
    }
    // Exclusive, infallible installation. No allocation or user code below.
    targets.public.total_deposits_savings = closing;
    *targets.number = release.number;
    *targets.journal = next;
    *targets.record = bytes;
    *targets.head = head;
    Ok(release)
}
