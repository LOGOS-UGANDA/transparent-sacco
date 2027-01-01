//! Synthetic ledger state, real local LEZ signatures. No wallet or network.
use lee::{PrivateKey, PublicKey, Signature};
use sacco_ledger_core::transition::register::savings::checkpoint::approval::publication::Journal;
use sacco_ledger_core::{
    codec::{decode, encode},
    transition::register::{
        anchor_id, commitment,
        savings::{
            checkpoint::{
                approval::{
                    approve, confirm_approval, preview, ApprovalLedger, Evidence, Participants,
                    Report,
                },
                carry, freeze, recover, Head, HoldReason, Ledger, Record, Scope,
            },
            Error,
        },
        Decision, Entry, Register, Request,
    },
    AccountId, Deposit, DepositType, Sacco,
};
use sacco_ledger_local_client::savings_signatures::SavingsSignatures;

#[path = "savings_approvals/capital.rs"]
mod capital;
#[path = "savings_approvals/mixed.rs"]
mod mixed;
#[path = "savings_approvals/publication.rs"]
mod publication;

fn id(n: u8) -> AccountId {
    AccountId::new([n; 32])
}
fn key(n: u8) -> PrivateKey {
    PrivateKey::try_new([n; 32]).expect("fixture")
}
fn public(n: u8) -> PublicKey {
    PublicKey::new_from_private_key(&key(n))
}
fn signer(n: u8) -> AccountId {
    AccountId::from(&public(n))
}
fn people() -> Participants {
    Participants {
        preparer: signer(2),
        reviewer: signer(3),
    }
}

struct Host {
    journal: Option<Journal>,
    before_write: Option<fn(&mut Host)>,
    scope: Scope,
    public: Sacco,
    book: Register,
    head: Head,
    record: Vec<u8>,
    month: &'static str,
    report: u64,
    evidence: Option<Evidence>,
    approvals: Option<SavingsSignatures>,
    conflict: bool,
}

impl Ledger for Host {
    fn scope(&self) -> Scope {
        self.scope
    }
    fn shard(&self, account: AccountId) -> Vec<u8> {
        let Scope {
            program,
            sacco,
            register,
        } = self.scope;
        if account == sacco {
            self.journal
                .as_ref()
                .map_or_else(|| encode(&self.public), |j| j.public_shard(&self.public))
        } else if account == register {
            encode(&self.book)
        } else if account == anchor_id(program, sacco) {
            commitment(sacco, register).to_vec()
        } else {
            vec![]
        }
    }
    fn authorized(&self, id: AccountId) -> bool {
        id == self.scope.register || id == people().preparer
    }
    fn report_number(&self) -> u64 {
        self.report
    }
    fn settled_version(&self) -> u64 {
        self.journal.as_ref().map_or(0, Journal::settled_version)
    }
    fn scheduled_month(&self) -> Option<&str> {
        Some(self.month)
    }
    fn checkpoint_head(&self) -> Option<Head> {
        Some(self.head)
    }
    fn checkpoint_bytes(&self, head: Head) -> Option<Vec<u8>> {
        (head == self.head).then(|| self.record.clone())
    }
    fn commit_checkpoint(&mut self, expected: Head, next: Record) -> Result<(), Error> {
        if self.conflict || self.head != expected {
            return Err(Error::InvalidCheckpoint);
        }
        self.head = next.head();
        self.record = next.bytes().to_vec();
        Ok(())
    }
}

impl ApprovalLedger for Host {
    fn evidence(&self, _: Head, _: AccountId) -> Option<Evidence> {
        self.evidence.clone()
    }
    fn signed_by(&self, who: AccountId, message: Head) -> bool {
        self.approvals
            .as_ref()
            .is_some_and(|proofs| proofs.signed_by(who, message))
    }
}

fn initial() -> Host {
    let scope = Scope {
        program: id(1),
        sacco: id(4),
        register: id(7),
    };
    let book = Register::new(scope.sacco);
    let mut public = Sacco::register("Test".into(), "001".into(), id(8), signer(2));
    public.is_active = true;
    public.is_verified = true;
    public.approvers.push(signer(3));
    let record = Record::from_finalized(scope, 0, None, 0, book.clone()).expect("fresh");
    Host {
        journal: None,
        before_write: None,
        scope,
        public,
        book,
        head: record.head(),
        record: record.bytes().to_vec(),
        month: "2026-11",
        report: 0,
        approvals: None,
        conflict: false,
        evidence: Some(Evidence {
            network: [1; 32],
            policy: 1,
            reconciled_statements: [3; 32],
            disclosure_review: [4; 32],
            statements_matched: true,
            safe_to_disclose: true,
            distinct_people_verified: true,
            unresolved_disputes: false,
            salt: [5; 32],
        }),
    }
}

fn add(
    host: &mut Host,
    rows: &mut Vec<Entry>,
    kind: DepositType,
    recorder: AccountId,
    amount: u128,
) {
    let n = u8::try_from(rows.len()).expect("small");
    let request = Request {
        id: [n + 10; 32],
        provider: "MTN".into(),
        destination: "SACCO".into(),
        receipt: id(n + 40),
        payment: Deposit {
            sacco_id: host.scope.sacco,
            member_id: id(n + 80),
            amount,
            deposit_type: kind,
            reference: format!("REF-{n}"),
            recorded_by: recorder,
            confirmed_by_member: false,
        },
    };
    let expected = rows
        .iter()
        .filter(|r| r.request.payment.deposit_type == kind)
        .count() as u64
        + 1;
    let Decision::Append { register, entry } =
        host.book.check(rows, request, expected).expect("valid")
    else {
        panic!("unexpected replay")
    };
    host.book = register;
    rows.push(*entry);
}

fn group(host: &mut Host, rows: &mut Vec<Entry>) {
    for amount in [100_000, 120_000, 80_000, 110_000, 90_000] {
        add(host, rows, DepositType::Savings, signer(2), amount);
    }
}
fn ready() -> (Host, Vec<Entry>, Report) {
    let mut host = initial();
    let mut rows = vec![];
    group(&mut host, &mut rows);
    let v = freeze(&mut host, signer(2), &rows, &[]).expect("freeze");
    let report = preview(&host, people(), v, &rows, &[]).expect("eligible");
    (host, rows, report)
}

fn signatures(report: &Report) -> SavingsSignatures {
    SavingsSignatures {
        preparer: (
            public(2),
            Signature::new(&key(2), &report.preparer_message()),
        ),
        reviewer: (
            public(3),
            Signature::new(&key(3), &report.reviewer_message()),
        ),
    }
}

#[test]
fn signed_once_private_only_and_rechecked_after_recovery() {
    let (mut host, rows, report) = ready();
    assert_eq!(
        (
            report.opening,
            report.increase,
            report.closing,
            report.next_report
        ),
        (0, 500_000, 500_000, 1)
    );
    let public_before = encode(&host.public);
    let register_before = encode(&host.book);
    let proofs = signatures(&report);
    assert!(proofs.verify(&report));
    let saved = encode(&(&report, &proofs));
    host.approvals = Some(proofs);
    assert!(confirm_approval(&host, &report, &rows, &[]).is_err());
    host.conflict = true;
    let original = host.head;
    assert!(approve(&mut host, &report, &rows, &[]).is_err());
    assert_eq!(host.head, original);
    host.conflict = false;
    approve(&mut host, &report, &rows, &[]).expect("joint approval");
    let committed = host.head;
    assert_eq!(host.record.len(), 359);
    assert_eq!(&host.record[..4], b"SAV2");
    assert!(
        recover(&host, signer(2), &rows, &[])
            .expect("restore")
            .approval_recorded
    );
    host.approvals = None;
    drop(report);
    let (report, restored): (Report, SavingsSignatures) = decode(&saved).expect("private archive");
    assert!(confirm_approval(&host, &report, &rows, &[]).is_err());
    host.approvals = Some(restored);
    confirm_approval(&host, &report, &rows, &[]).expect("lost response");
    assert!(approve(&mut host, &report, &rows, &[]).is_err());
    assert_eq!(host.head, committed);
    assert_eq!(public_before, encode(&host.public));
    assert_eq!(register_before, encode(&host.book));
}

#[test]
fn rejects_missing_duplicate_wrong_key_and_swapped_signatures() {
    let (mut host, rows, report) = ready();
    let head = host.head;
    assert_eq!(
        approve(&mut host, &report, &rows, &[]),
        Err(Error::Unauthorized)
    );
    let mut same = signatures(&report);
    same.reviewer = same.preparer.clone();
    let mut swapped = signatures(&report);
    std::mem::swap(&mut swapped.reviewer.1, &mut swapped.preparer.1);
    let mut wrong = signatures(&report);
    wrong.reviewer = (
        public(5),
        Signature::new(&key(5), &report.reviewer_message()),
    );
    let mut corrupted = signatures(&report);
    corrupted.preparer.1.value[0] ^= 1;
    for proofs in [same, swapped, wrong, corrupted] {
        assert!(!proofs.verify(&report));
        host.approvals = Some(proofs);
        assert_eq!(
            approve(&mut host, &report, &rows, &[]),
            Err(Error::Unauthorized)
        );
        assert_eq!(host.head, head);
    }
}

#[test]
fn current_committee_only_no_self_review_or_auditor_override() {
    let (mut host, rows, report) = ready();
    for reviewer in [signer(2), signer(4), host.scope.register, host.scope.sacco] {
        assert!(preview(
            &host,
            Participants {
                reviewer,
                ..people()
            },
            1,
            &rows,
            &[]
        )
        .is_err());
    }
    host.approvals = Some(signatures(&report));
    for role in [signer(2), signer(3)] {
        host.public.supervisory_committee = vec![role];
        assert_eq!(
            approve(&mut host, &report, &rows, &[]),
            Err(Error::Unauthorized)
        );
    }
    host.public.supervisory_committee.clear();
    host.public.is_verified = false;
    assert!(approve(&mut host, &report, &rows, &[]).is_err());
    host.public.is_verified = true;
    approve(&mut host, &report, &rows, &[]).expect("valid");
    host.public.approvers.pop();
    assert!(confirm_approval(&host, &report, &rows, &[]).is_err());
}

#[test]
fn recorder_conflict_only_for_savings_in_the_frozen_pending_group() {
    let mut host = initial();
    let mut rows = vec![];
    add(
        &mut host,
        &mut rows,
        DepositType::Savings,
        signer(3),
        100_000,
    );
    group(&mut host, &mut rows);
    let v = freeze(&mut host, signer(2), &rows, &[]).expect("freeze");
    assert!(matches!(
        preview(&host, people(), v, &rows, &[]),
        Err(Error::Unauthorized)
    ));

    let mut host = initial();
    let mut rows = vec![];
    add(
        &mut host,
        &mut rows,
        DepositType::Savings,
        signer(3),
        100_000,
    );
    let previous =
        Record::from_finalized(host.scope, 1, Some("2026-10"), 100_000, host.book.clone())
            .expect("opening");
    host.head = previous.head();
    host.record = previous.bytes().to_vec();
    host.report = 1;
    host.public.total_deposits_savings = 100_000;
    add(
        &mut host,
        &mut rows,
        DepositType::ShareCapital,
        signer(3),
        30_000,
    );
    group(&mut host, &mut rows);
    let v = freeze(&mut host, signer(2), &rows, &[]).expect("freeze");
    let report = preview(&host, people(), v, &rows, &[]).expect("eligible");
    host.approvals = Some(signatures(&report));
    add(
        &mut host,
        &mut rows,
        DepositType::Savings,
        signer(3),
        300_000,
    );
    assert!(approve(&mut host, &report, &rows[..rows.len() - 1], &[]).is_err());
    approve(&mut host, &report, &rows, &[]).expect("late receipt remains pending");
    assert_eq!((report.increase, report.closing), (500_000, 600_000));
}

#[test]
fn signed_amounts_context_and_evidence_cannot_be_changed() {
    let (mut host, rows, report) = ready();
    let initial = host.head;
    host.approvals = Some(signatures(&report));
    let mut altered = report.clone();
    altered.increase += 1;
    altered.closing += 1;
    assert!(approve(&mut host, &altered, &rows, &[]).is_err());
    host.approvals = Some(signatures(&altered));
    assert!(approve(&mut host, &altered, &rows, &[]).is_err());
    host.approvals = Some(signatures(&report));
    for field in 0..4 {
        let mut evidence = report.evidence.clone();
        match field {
            0 => evidence.network[0] ^= 1,
            1 => evidence.reconciled_statements[0] ^= 1,
            2 => evidence.disclosure_review[0] ^= 1,
            _ => evidence.salt[0] ^= 1,
        }
        host.evidence = Some(evidence);
        let updated = preview(&host, people(), 1, &rows, &[]).expect("revised");
        assert!(approve(&mut host, &report, &rows, &[]).is_err());
        assert_eq!(
            approve(&mut host, &updated, &rows, &[]),
            Err(Error::Unauthorized)
        );
    }
    assert_eq!(initial, host.head);
}

#[test]
fn privacy_and_reconciliation_holds_cannot_be_signed_away() {
    let (mut host, rows, report) = ready();
    host.approvals = Some(signatures(&report));
    host.evidence = None;
    assert!(approve(&mut host, &report, &rows, &[]).is_err());
    for field in 0..7 {
        let mut evidence = report.evidence.clone();
        match field {
            0 => evidence.distinct_people_verified = false,
            1 => evidence.unresolved_disputes = true,
            2 => evidence.policy = 2,
            3 => evidence.disclosure_review = [0; 32],
            4 => evidence.statements_matched = false,
            5 => evidence.safe_to_disclose = false,
            _ => evidence.reconciled_statements = [0; 32],
        }
        host.evidence = Some(evidence);
        assert_eq!(
            approve(&mut host, &report, &rows, &[]),
            Err(Error::NotEligible)
        );
    }
    for amounts in [vec![], vec![1; 4], vec![41, 15, 15, 15, 14]] {
        let mut host = initial();
        let mut rows = vec![];
        for amount in amounts {
            add(
                &mut host,
                &mut rows,
                DepositType::Savings,
                signer(2),
                amount,
            );
        }
        let v = freeze(&mut host, signer(2), &rows, &[]).expect("freeze");
        host.approvals = Some(signatures(&report));
        assert_eq!(
            approve(&mut host, &report, &rows, &[]),
            Err(Error::NotEligible)
        );
        assert!(preview(&host, people(), v, &rows, &[]).is_err());
    }
}

#[test]
fn carry_expires_proofs_even_for_identical_money_and_recovers_next_approval() {
    let (mut host, rows, old) = ready();
    host.approvals = Some(signatures(&old));
    approve(&mut host, &old, &rows, &[]).expect("first");
    carry(
        &mut host,
        signer(2),
        1,
        HoldReason::Reconciliation,
        &rows,
        &[],
    )
    .expect("close");
    assert!(confirm_approval(&host, &old, &rows, &[]).is_err());
    assert!(
        !recover(&host, signer(2), &rows, &[])
            .expect("held")
            .approval_recorded
    );
    host.month = "2026-12";
    let v = freeze(&mut host, signer(2), &rows, &[]).expect("next");
    let new = preview(&host, people(), v, &rows, &[]).expect("eligible again");
    assert_eq!(new.increase, old.increase);
    assert!(approve(&mut host, &old, &rows, &[]).is_err());
    assert!(approve(&mut host, &new, &rows, &[]).is_err());
    host.approvals = Some(signatures(&new));
    approve(&mut host, &new, &rows, &[]).expect("fresh signatures");
    assert_eq!(host.record.len(), 359);
    let state = recover(&host, signer(2), &rows, &[]).expect("approved after prior hold");
    assert!(state.approval_recorded && state.last_hold == Some((1, HoldReason::Reconciliation)));
    confirm_approval(&host, &new, &rows, &[]).expect("restored");
    host.evidence.as_mut().expect("evidence").network[0] ^= 1;
    let mut revised = new.clone();
    revised.evidence = host.evidence.clone().expect("current");
    host.approvals = Some(signatures(&revised));
    assert!(confirm_approval(&host, &revised, &rows, &[]).is_err());
}
