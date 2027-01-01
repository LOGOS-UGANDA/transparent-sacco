//! The trusted host here is the exclusive in-memory test ledger.
//! Synthetic authorization flags are not signatures or settlement.
#[path = "savings_checkpoints/recovery.rs"]
mod recovery;
mod support;

use sacco_ledger_core::{
    codec::{decode, encode},
    transition::register::{
        anchor_id, commitment, record_repayment,
        savings::{
            checkpoint::{carry, freeze, recover, review, Head, HoldReason, Ledger, Record, Scope},
            Error, Review,
        },
        Decision, Entry, Register, RepaymentEntry,
    },
    AccountId, DepositType, Instruction,
};
use support::{aid, context, descriptor, instruction, roles, verified_sacco, PROGRAM};

struct Host {
    db: support::Ledger,
    scope: Scope,
    state: Option<Vec<u8>>,
    head: Option<Head>,
    fail_commit: bool,
    #[cfg(target_os = "linux")]
    disk: Option<sacco_ledger_program::checkpoint_store::Store<recovery::Synthetic>>,
    report: u64,
    month: Option<&'static str>,
    signed: Vec<AccountId>,
}

impl Ledger for Host {
    fn scope(&self) -> Scope {
        self.scope
    }
    fn shard(&self, id: AccountId) -> Vec<u8> {
        self.db.raw(id)
    }
    fn authorized(&self, id: AccountId) -> bool {
        self.signed.contains(&id)
    }
    fn report_number(&self) -> u64 {
        self.report
    }
    fn scheduled_month(&self) -> Option<&str> {
        self.month
    }
    fn checkpoint_head(&self) -> Option<Head> {
        #[cfg(target_os = "linux")]
        if let Some(store) = &self.disk {
            return store.head().ok();
        }
        self.head
    }
    fn checkpoint_bytes(&self, _head: Head) -> Option<Vec<u8>> {
        #[cfg(target_os = "linux")]
        if let Some(store) = &self.disk {
            return store.read(_head).ok();
        }
        self.state.clone()
    }
    fn commit_checkpoint(&mut self, expected: Head, next: Record) -> Result<(), Error> {
        #[cfg(target_os = "linux")]
        if let Some(store) = &self.disk {
            if self.fail_commit {
                store.stage(&next).map_err(|_| Error::InvalidCheckpoint)?;
                return Err(Error::InvalidCheckpoint);
            }
            return store
                .commit(expected, &next)
                .map_err(|_| Error::InvalidCheckpoint);
        }
        if self.fail_commit || self.head != Some(expected) {
            return Err(Error::InvalidCheckpoint);
        }
        self.head = Some(next.head());
        self.state = Some(next.bytes().to_vec());
        Ok(())
    }
}

impl Host {
    fn book(&self) -> Register {
        self.db.decode(self.scope.register).expect("registered")
    }

    // Seed additional fictional contributors using the ledger's acceptance rules.
    fn append(&mut self, rows: &mut Vec<Entry>, kind: DepositType) {
        let n = u8::try_from(rows.len()).expect("small fixture");
        let mut request = rows[0].request.clone();
        request.id = [n + 50; 32];
        request.receipt = aid(n + 80);
        request.payment.member_id = aid(n + 100);
        request.payment.deposit_type = kind;
        request.payment.reference = format!("S-{n}");
        let next = rows
            .iter()
            .filter(|e| e.request.payment.deposit_type == kind)
            .count() as u64
            + 1;
        let Decision::Append { register, entry } =
            self.book().check(rows, request, next).expect("valid")
        else {
            panic!("unexpected replay");
        };
        rows.push(*entry);
        self.db.put(self.scope.register, &register);
    }

    fn settle_fixture(&mut self, total: u128) {
        self.report = 1;
        let record = Record::from_finalized(self.scope, 1, Some("2026-11"), total, self.book())
            .expect("reconciled");
        self.head = Some(record.head());
        self.state = Some(record.bytes().to_vec());
        let mut public = self.db.sacco(aid(1));
        public.total_deposits_savings = total;
        self.db.put(aid(1), &public);
    }
}

fn setup(count: usize) -> (Host, Vec<Entry>) {
    let mut db = support::Ledger::new();
    let sacco = verified_sacco(&mut db);
    let member = support::enrollment::enrollment(6, 16, vec![], true);
    db.execute(
        &support::enrollment::accounts(&member),
        support::enrollment::call(&member),
    );
    let first = context(7);
    db.execute(&roles(&first), instruction(&first));
    let mut rows = vec![db.decode(first.accounts[1].id()).expect("first receipt")];
    let scope = Scope {
        program: PROGRAM,
        sacco,
        register: first.accounts[2].id(),
    };
    let record = Record::from_finalized(scope, 0, None, 0, Register::new(sacco)).expect("fresh");
    let mut host = Host {
        db,
        scope,
        report: 0,
        month: Some("2026-12"),
        signed: vec![aid(2), scope.register],
        state: Some(record.bytes().to_vec()),
        head: Some(record.head()),
        fail_commit: false,
        #[cfg(target_os = "linux")]
        disk: None,
    };
    for _ in 1..count {
        host.append(&mut rows, DepositType::Savings);
    }
    (host, rows)
}

#[test]
fn ninety_valid_receipts_cannot_hide_the_latest_ten() {
    let (mut host, mut rows) = setup(90);
    let older = host.book();
    for _ in 0..10 {
        host.append(&mut rows, DepositType::Savings);
    }
    let current = host.book();
    assert_eq!(
        freeze(&mut host, aid(2), &rows[..90], &[]),
        Err(Error::InvalidHistory)
    );
    let version = freeze(&mut host, aid(2), &rows, &[]).expect("complete history");
    assert_eq!(version, 1);
    // Even a matching pair of older register and receipts is now stale.
    host.db.put(host.scope.register, &older);
    assert_eq!(
        review(&mut host, aid(2), version, &rows[..90], &[]),
        Err(Error::InvalidHistory)
    );
    host.db.put(host.scope.register, &current);
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[]),
        Ok(Review::Candidate {
            increase: 10_000_000,
            closing: 10_000_000
        })
    );
    assert_eq!(host.db.sacco(aid(1)).total_deposits_savings, 0);
}

#[test]
fn actual_deposit_after_freeze_stays_pending_and_old_history_cannot_replace_live() {
    let (mut host, mut rows) = setup(1);
    let public = host.shard(aid(1));
    let version = freeze(&mut host, aid(2), &rows, &[]).expect("first freeze");
    let mut second = context(8);
    second.history = rows.clone();
    second.enroll = false;
    second.expected = 2;
    let mut call = instruction(&second);
    if let Instruction::RecordDeposit { reference, .. } = &mut call {
        *reference = "MPZA-1002".into();
    }
    host.db.execute(&roles(&second), call);
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[]),
        Err(Error::InvalidHistory)
    );
    rows.push(
        host.db
            .decode(second.accounts[1].id())
            .expect("second receipt"),
    );
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[]),
        Ok(Review::Hold)
    );
    assert_eq!(host.shard(aid(1)), public);
    carry(&mut host, aid(2), version, HoldReason::Privacy, &rows, &[]).expect("carry");
    host.month = Some("2027-01");
    assert_eq!(
        freeze(&mut host, aid(2), &rows[..1], &[]),
        Err(Error::InvalidHistory)
    );
    assert_eq!(freeze(&mut host, aid(2), &rows, &[]), Ok(2));
}

#[test]
fn exact_opening_excludes_already_reported_rows_and_late_entries() {
    let (mut host, mut rows) = setup(5);
    host.settle_fixture(500_000);
    host.append(&mut rows, DepositType::ShareCapital);
    for _ in 0..5 {
        host.append(&mut rows, DepositType::Savings);
    }
    let version = freeze(&mut host, aid(2), &rows, &[]).expect("freeze");
    let expected = Ok(Review::Candidate {
        increase: 500_000,
        closing: 1_000_000,
    });
    assert_eq!(review(&mut host, aid(2), version, &rows, &[]), expected);
    host.append(&mut rows, DepositType::Savings);
    host.append(&mut rows, DepositType::ShareCapital);
    let current = host.shard(host.scope.register);
    rows[6].request.payment.confirmed_by_member = true;
    for _ in 0..2 {
        assert_eq!(review(&mut host, aid(2), version, &rows, &[]), expected);
    }
    assert_eq!(current, host.shard(host.scope.register));
    assert_eq!(host.db.sacco(aid(1)).total_deposits_savings, 500_000);
    rows.last_mut().expect("suffix").request.payment.amount += 1;
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[]),
        Err(Error::InvalidHistory)
    );
}

#[test]
fn cannot_swap_register_anchor_program_or_owner_or_reenroll() {
    let (mut host, rows) = setup(5);
    let original = host.scope;
    host.scope.register = descriptor(17).id();
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::InvalidBinding)
    );
    host.scope = Scope {
        program: aid(81),
        ..original
    };
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::InvalidBinding)
    );
    host.scope = original;
    let anchor = anchor_id(PROGRAM, aid(1));
    host.db.put(anchor, &commitment(aid(1), aid(55)));
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::InvalidBinding)
    );
    host.db.put(anchor, &commitment(aid(1), original.register));
    host.db.put(original.register, &Register::new(aid(7)));
    assert_eq!(
        freeze(&mut host, aid(2), &[], &[]),
        Err(Error::InvalidBinding)
    );
    host.db.put(original.register, &[0_u8; 80]);
    assert_eq!(
        freeze(&mut host, aid(2), &[], &[]),
        Err(Error::InvalidHistory)
    );
    host.state = None;
    host.db.put(original.register, &Register::new(aid(1)));
    assert_eq!(
        freeze(&mut host, aid(2), &[], &[]),
        Err(Error::InvalidCheckpoint)
    );
}

#[test]
fn verify_current_register_and_preparer_authority_on_every_read() {
    let (mut host, rows) = setup(5);
    host.signed = vec![aid(2)];
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::Unauthorized)
    );
    host.signed = vec![host.scope.register, aid(44)];
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        freeze(&mut host, aid(44), &rows, &[]),
        Err(Error::Unauthorized)
    );
    host.signed.push(aid(2));
    let version = freeze(&mut host, aid(2), &rows, &[]).expect("valid");
    host.db.set_approvers(aid(1), &[aid(44)], 1);
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[]),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        review(&mut host, aid(44), version, &rows, &[]),
        Err(Error::InvalidCheckpoint)
    );
    let mut public = host.db.sacco(aid(1));
    public.is_active = false;
    host.db.put(aid(1), &public);
    assert_eq!(
        carry(&mut host, aid(44), version, HoldReason::Privacy, &rows, &[]),
        Err(Error::Unauthorized)
    );
}

#[test]
fn wrong_opening_stale_report_and_same_amount_fork_fail_closed() {
    let (mut host, rows) = setup(5);
    host.settle_fixture(400_000);
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::InvalidOpening)
    );
    host.settle_fixture(500_000);
    host.month = Some("2026-11");
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::InvalidCheckpoint)
    );
    host.month = Some("2026-12");
    let version = freeze(&mut host, aid(2), &rows, &[]).expect("quiet");
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[]),
        Ok(Review::NoNewSavings)
    );
    host.report = 0;
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[]),
        Err(Error::InvalidOpening)
    );
    host.report = 1;
    let mut public = host.db.sacco(aid(1));
    public.total_deposits_savings += 1;
    host.db.put(aid(1), &public);
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[]),
        Err(Error::InvalidOpening)
    );
    public.total_deposits_savings -= 1;
    host.db.put(aid(1), &public);
    let mut fork = Register::new(aid(1));
    let mut changed = rows.clone();
    changed[2].request.payment.reference = "OTHER".into();
    for (i, row) in changed.iter().enumerate() {
        let Decision::Append { register, .. } = fork
            .check(&changed[..i], row.request.clone(), row.category_number)
            .expect("valid fork")
        else {
            panic!("replay")
        };
        fork = register;
    }
    host.db.put(host.scope.register, &fork);
    assert_eq!(
        review(&mut host, aid(2), version, &changed, &[]),
        Err(Error::InvalidHistory)
    );
}

#[test]
fn held_entries_survive_rollover_and_stale_versions_cannot_replace_a_review() {
    let (mut host, mut rows) = setup(4);
    for month in [None, Some("2026-13")] {
        host.month = month;
        assert_eq!(
            freeze(&mut host, aid(2), &rows, &[]),
            Err(Error::InvalidCheckpoint)
        );
    }
    host.month = Some("2026-12");
    let first = freeze(&mut host, aid(2), &rows, &[]).expect("freeze");
    host.append(&mut rows, DepositType::Savings);
    assert_eq!(
        review(&mut host, aid(2), first, &rows, &[]),
        Ok(Review::Hold)
    );
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::InvalidCheckpoint)
    );
    assert_eq!(
        carry(&mut host, aid(2), first, HoldReason::NoActivity, &rows, &[]),
        Err(Error::InvalidCheckpoint)
    );
    carry(&mut host, aid(2), first, HoldReason::Privacy, &rows, &[]).expect("keep all four");
    assert!(
        recover(&host, aid(2), &rows, &[]).expect("held").last_hold
            == Some((first, HoldReason::Privacy))
    );
    for month in ["2026-12", "2026-11"] {
        host.month = Some(month);
        assert_eq!(
            freeze(&mut host, aid(2), &rows, &[]),
            Err(Error::InvalidCheckpoint)
        );
    }
    host.month = Some("2027-01");
    let second = freeze(&mut host, aid(2), &rows, &[]).expect("new month");
    assert_eq!(second, first + 1);
    assert_eq!(
        review(&mut host, aid(2), first, &rows, &[]),
        Err(Error::InvalidCheckpoint)
    );
    assert_eq!(
        carry(&mut host, aid(2), first, HoldReason::Privacy, &rows, &[]),
        Err(Error::InvalidCheckpoint)
    );
    assert_eq!(
        review(&mut host, aid(2), second, &rows, &[]),
        Ok(Review::Candidate {
            increase: 500_000,
            closing: 500_000
        })
    );
}

#[test]
fn later_repayment_must_be_verified_but_does_not_change_savings() {
    let (mut host, rows) = setup(5);
    let version = freeze(&mut host, aid(2), &rows, &[]).expect("freeze");
    let payment = RepaymentEntry {
        sacco: aid(1),
        member: aid(90),
        loan: aid(91),
        receipt: aid(92),
        recorder: aid(2),
        category_number: 1,
        request_id: [110; 32],
        provider: "MTN".into(),
        destination: "merchant-1".into(),
        reference: "LOAN".into(),
        amount: 100,
    };
    let post =
        record_repayment(&encode(&host.book()), &payment, &[], &rows).expect("valid repayment");
    host.db.put(
        host.scope.register,
        &decode::<Register>(&post).expect("updated"),
    );
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[]),
        Err(Error::InvalidHistory)
    );
    assert_eq!(
        review(&mut host, aid(2), version, &rows, &[payment]),
        Ok(Review::Candidate {
            increase: 500_000,
            closing: 500_000
        })
    );
}
