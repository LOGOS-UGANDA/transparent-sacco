use super::*;
use sacco_ledger_core::{
    effect::SaccoEffect,
    transition::{
        register::savings::checkpoint::approval::publication::{
            publish, report_id, PublicationLedger, Targets,
        },
        sacco,
    },
    Totals,
};

impl PublicationLedger for Host {
    fn journal(&self) -> &Journal {
        self.journal.as_ref().expect("activated")
    }

    fn targets(&mut self) -> Result<Targets<'_>, Error> {
        if self.conflict {
            return Err(Error::InvalidCheckpoint);
        }
        if let Some(change) = self.before_write.take() {
            change(self);
        }
        Ok(Targets {
            public: &mut self.public,
            number: &mut self.report,
            journal: self.journal.as_mut().expect("activated"),
            head: &mut self.head,
            record: &mut self.record,
            book: &self.book,
        })
    }
}

fn activate(host: &mut Host, month: Option<&str>) {
    host.journal = Some(
        Journal::activate(
            host.scope,
            [1; 32],
            host.report,
            month,
            host.public.total_deposits_savings,
        )
        .expect("activate reconciled journal"),
    );
}

fn sign(host: &mut Host, report: &Report, rows: &[Entry]) {
    host.approvals = Some(signatures(report));
    approve(host, report, rows, &[]).expect("save both approvals");
}

fn approved() -> (Host, Vec<Entry>, Report) {
    let (mut host, rows, report) = ready();
    activate(&mut host, None);
    sign(&mut host, &report, &rows);
    (host, rows, report)
}

fn snapshot(host: &Host) -> (Sacco, u64, Journal, Head, Vec<u8>) {
    (
        host.public.clone(),
        host.report,
        host.journal().clone(),
        host.head,
        host.record.clone(),
    )
}

fn reject(host: &mut Host, report: &Report, rows: &[Entry]) {
    let before = snapshot(host);
    assert!(publish(host, report, rows, &[]).is_err());
    assert!(snapshot(host) == before);
}

#[test]
fn frozen_savings_publish_once_late_receipt_enters_only_next_release() {
    let mut host = initial();
    let mut rows = vec![];
    for _ in 0..40 {
        add(
            &mut host,
            &mut rows,
            DepositType::Savings,
            signer(2),
            200_000,
        );
    }
    host.report = 8;
    host.public.total_deposits_savings = 8_000_000;
    host.public.total_expenses = 71;
    let prior =
        Record::from_finalized(host.scope, 8, Some("2026-10"), 8_000_000, host.book.clone())
            .expect("reconciled opening");
    host.head = prior.head();
    host.record = prior.bytes().to_vec();
    activate(&mut host, Some("2026-10"));
    for amount in [500_000, 300_000, 700_000, 200_000, 300_000] {
        add(
            &mut host,
            &mut rows,
            DepositType::Savings,
            signer(2),
            amount,
        );
    }
    let version = freeze(&mut host, signer(2), &rows, &[]).expect("freeze November");
    let report = preview(&host, people(), version, &rows, &[]).expect("preview November");
    sign(&mut host, &report, &rows);
    add(
        &mut host,
        &mut rows,
        DepositType::Savings,
        signer(2),
        100_000,
    );
    reject(&mut host, &report, &rows[..45]);
    let book = encode(&host.book);
    let anchor = anchor_id(host.scope.program, host.scope.sacco);
    let binding = host.shard(anchor);
    let mut expected = host.public.clone();
    expected.total_deposits_savings = 10_000_000;
    let result = publish(&mut host, &report, &rows, &[]).expect("publish report nine");
    assert_eq!(host.public, expected);
    assert_eq!(host.shard(anchor), binding);
    assert_eq!(encode(&host.book), book);
    let previous = report_id(host.scope.program, host.scope.sacco, 8);
    let ninth = report_id(host.scope.program, host.scope.sacco, 9);
    assert!(host.journal().lookup(ninth) == Some(&result));
    // Exact public wire allowlist. No private identifiers, receipt metadata or evidence.
    assert_eq!(
        encode(&result),
        encode(&(
            host.scope.sacco,
            9_u64,
            Some(previous),
            "2026-11",
            1_u32,
            2_000_000_u128,
            10_000_000_u128,
            result.approval
        ))
    );
    let status = recover(&host, signer(2), &rows, &[]).expect("recover after publication");
    assert!(
        status.active_version.is_none() && !status.approval_recorded && status.last_hold.is_none()
    );
    assert!(freeze(&mut host, signer(2), &rows, &[]).is_err());
    let after = snapshot(&host);
    assert!(publish(&mut host, &report, &[], &[]).expect("retry report nine") == result);
    assert!(snapshot(&host) == after);
    let mut conflict = report.clone();
    conflict.increase += 1;
    reject(&mut host, &conflict, &rows);

    host.month = "2026-12";
    group(&mut host, &mut rows);
    let next = freeze(&mut host, signer(2), &rows, &[]).expect("freeze December");
    assert_eq!(next, version + 1);
    let second = preview(&host, people(), next, &rows, &[]).expect("preview new receipts");
    assert_eq!(second.increase, 600_000);
    sign(&mut host, &second, &rows);
    let posted = publish(&mut host, &second, &rows, &[]).expect("publish report ten");
    assert_eq!(posted.previous, Some(ninth));
    assert_eq!((posted.number, posted.closing), (10, 10_600_000));
    let latest = snapshot(&host);
    assert!(publish(&mut host, &report, &[], &[]).expect("retrieve earlier report") == result);
    assert!(latest == snapshot(&host));
}

#[test]
fn both_sides_stay_unchanged_on_public_private_or_lock_failure() {
    let (mut host, rows, report) = approved();
    host.conflict = true;
    reject(&mut host, &report, &rows);
    host.conflict = false;
    let original = snapshot(&host);
    host.before_write = Some(|h| h.public.total_expenses += 1);
    reject_after_competing_write(&mut host, &report, &rows);
    host.public.total_expenses -= 1;
    assert!(snapshot(&host) == original);
    host.before_write = Some(|h| h.record[0] ^= 1);
    reject_after_competing_write(&mut host, &report, &rows);
    host.record[0] ^= 1;
    assert!(snapshot(&host) == original);
    host.before_write = Some(|h| h.head[0] ^= 1);
    reject_after_competing_write(&mut host, &report, &rows);
    host.head[0] ^= 1;
    assert!(snapshot(&host) == original);
    publish(&mut host, &report, &rows, &[]).expect("retry after conflict");
}

fn reject_after_competing_write(host: &mut Host, report: &Report, rows: &[Entry]) {
    assert!(matches!(
        publish(host, report, rows, &[]),
        Err(Error::InvalidCheckpoint)
    ));
    assert!(host.before_write.is_none());
}

#[test]
fn approval_must_still_match_authority_schedule_and_complete_history() {
    let (mut host, rows, report) = ready();
    activate(&mut host, None);
    host.approvals = Some(signatures(&report));
    reject(&mut host, &report, &rows);
    sign(&mut host, &report, &rows);
    let mut changed = report.clone();
    changed.next_report += 1;
    reject(&mut host, &changed, &rows);
    changed = report.clone();
    changed.closing += 1;
    reject(&mut host, &changed, &rows);
    let mut altered = rows.clone();
    altered.swap(1, 2);
    reject(&mut host, &report, &altered);
    altered[1] = altered[2].clone();
    reject(&mut host, &report, &altered);
    host.month = "2026-12";
    reject(&mut host, &report, &rows);
    host.month = "2026-11";
    host.public.total_deposits_savings = 1;
    reject(&mut host, &report, &rows);
    host.public.total_deposits_savings = 0;
    host.approvals = None;
    reject(&mut host, &report, &rows);
    host.approvals = Some(signatures(&report));
    host.public.approvers.pop();
    reject(&mut host, &report, &rows);
    host.public.approvers.push(signer(3));
    host.evidence
        .as_mut()
        .expect("fixture evidence")
        .unresolved_disputes = true;
    reject(&mut host, &report, &rows);
    host.evidence
        .as_mut()
        .expect("fixture evidence")
        .unresolved_disputes = false;
    carry(
        &mut host,
        signer(2),
        report.version,
        HoldReason::Privacy,
        &rows,
        &[],
    )
    .expect("hold disputed release");
    reject(&mut host, &report, &rows);
}

#[test]
fn register_changed_at_commit_and_old_approval_after_settlement_are_rejected() {
    let (mut host, rows, report) = approved();
    let live = host.book.clone();
    host.before_write = Some(|h| h.book = Register::new(h.scope.sacco));
    reject(&mut host, &report, &rows);
    assert!(host.before_write.is_none());
    host.book = live;
    let saved = (host.head, host.record.clone());
    publish(&mut host, &report, &rows, &[]).expect("publish before restore");
    (host.head, host.record) = saved;
    assert!(recover(&host, signer(2), &rows, &[]).is_err());
    host.month = "2026-12";
    assert!(freeze(&mut host, signer(2), &rows, &[]).is_err());
    assert_eq!(host.public.total_deposits_savings, 500_000);
    assert_eq!(host.report, 1);
}

#[test]
fn carry_after_publication_preserves_the_new_opening_and_review_sequence() {
    let (mut host, mut rows, report) = approved();
    publish(&mut host, &report, &rows, &[]).expect("publish opening group");
    host.month = "2026-12";
    add(
        &mut host,
        &mut rows,
        DepositType::Savings,
        signer(2),
        70_000,
    );
    let v = freeze(&mut host, signer(2), &rows, &[]).expect("freeze small group");
    carry(&mut host, signer(2), v, HoldReason::Privacy, &rows, &[]).expect("carry small group");
    let status = recover(&host, signer(2), &rows, &[]).expect("recover after hold");
    assert!(status.last_hold == Some((v, HoldReason::Privacy)));
    host.month = "2027-01";
    group(&mut host, &mut rows);
    let next = freeze(&mut host, signer(2), &rows, &[]).expect("freeze all pending receipts");
    assert_eq!(next, v + 1);
    let second = preview(&host, people(), next, &rows, &[]).expect("preview combined group");
    sign(&mut host, &second, &rows);
    let posted = publish(&mut host, &second, &rows, &[]).expect("publish combined group");
    assert_eq!(
        (posted.number, posted.increase, posted.closing),
        (2, 570_000, 1_070_000)
    );
    assert!(recover(&host, signer(2), &rows, &[])
        .expect("recover after combined release")
        .last_hold
        .is_none());
}

#[test]
fn old_summary_blocked_before_and_after_release_even_after_ordinary_write() {
    let (mut host, rows, report) = approved();
    for posted in [false, true] {
        if posted {
            publish(&mut host, &report, &rows, &[]).expect("publish before legacy summary");
        }
        let raw = host.shard(host.scope.sacco);
        let updated = sacco::apply(
            SaccoEffect::ExecuteExpense {
                approver: signer(2),
                amount: 1,
            },
            &raw,
        )
        .expect("expense updates grouped SACCO");
        let mut public = host.public.clone();
        public.total_expenses += 1;
        assert_eq!(updated, host.journal().public_shard(&public));
        let effect = SaccoEffect::HoldTotals {
            label: "2026-11".into(),
            totals: Totals::of(&public),
            poster: signer(2),
        };
        assert!(std::panic::catch_unwind(|| sacco::apply(effect, &updated)).is_err());
    }
}
