mod support;
use sacco_ledger_core::{
    transition::register::{
        savings::grouped::{Report, Request},
        Register,
    },
    DepositType::Savings,
    Instruction,
};
use support::{
    reporting::{call, deposit, roles, start},
    *,
};

fn post(l: &mut Ledger, b: &Request) {
    l.execute(&roles(b), call(b));
}
fn reject(l: &mut Ledger, b: &Request) {
    let before = l.raw(b.register.id());
    let opening = totals(l);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| post(l, b))).is_err());
    assert_eq!(before, l.raw(b.register.id()));
    assert_eq!(opening, totals(l));
}
fn approved() -> (Ledger, Request) {
    let (mut l, mut b) = start();
    for n in 0..5 {
        deposit(&mut l, &mut b, n, Savings);
    }
    post(&mut l, &b);
    b.private = b.evaluate().expect("freeze").private;
    b.settle = true;
    (l, b)
}

/// Supply the isolated wallet harness with fictional requests accepted by the ledger.
#[test]
#[ignore = "requires a fresh SACCO_WALLET_FIXTURES scratch directory"]
fn wallet_reporting_fixtures() {
    use sacco_ledger_core::codec::encode;
    use std::io::Write;
    let dir = std::path::PathBuf::from(
        std::env::var_os("SACCO_WALLET_FIXTURES").expect("fixture directory"),
    );
    let export = |name: &str, b: &Request| {
        let mut file = std::fs::File::create_new(dir.join(name)).expect("new fixture");
        for role in roles(b) {
            file.write_all(&encode(&role.account_id)).expect("role");
        }
        file.write_all(&encode(&call(b))).expect("instruction");
    };
    let (mut l, mut b) = start();
    for n in 0..5 {
        deposit(&mut l, &mut b, n, Savings);
    }
    post(&mut l, &b);
    assert_eq!(totals(&l).deposits_savings, 0);
    export("freeze", &b);
    b.private = b.evaluate().expect("freeze").private;
    b.settle = true;
    deposit(&mut l, &mut b, 5, Savings);
    post(&mut l, &b);
    assert_eq!(totals(&l).deposits_savings, 500_000);
    export("settle", &b);
    reject(&mut l, &b);
}

#[test]
fn actual_receipts_flow_into_period_summary_once() {
    let (mut l, mut b) = approved();
    assert_eq!(totals(&l).deposits_savings, 0);
    deposit(&mut l, &mut b, 5, Savings);
    let slot = roles(&b)[3].account_id;
    post(&mut l, &b);
    let report: Report = l.decode(slot).expect("published group");
    assert_eq!((report.increase, report.number), (500_000, 1));
    assert_eq!(totals(&l).deposits_savings, 500_000);
    reject(&mut l, &b);
    let first = b.evaluate().expect("settlement");
    let summary = aid(209);
    l.execute(
        &[meta(aid(1)), meta(summary), meta(aid(2))],
        Instruction::PostPeriodSummary {
            label: b.public.month.clone(),
            totals: totals(&l),
        },
    );
    assert_eq!(l.summary(summary).deposits_savings, 500_000);
    b.public = first.public;
    b.public.sacco = l.sacco(aid(1));
    b.private = first.private;
    b.evidence.salt = [7; 32];
    b.settle = false;
    for n in 6..10 {
        deposit(&mut l, &mut b, n, Savings);
    }
    post(&mut l, &b);
    b.private = b.evaluate().expect("next freeze").private;
    b.settle = true;
    post(&mut l, &b);
    let next: Report = l.decode(roles(&b)[3].account_id).expect("second group");
    assert_eq!(next.previous, Some(slot));
    assert_eq!(next.closing, 1_000_000);
    assert_eq!(l.summary(summary).deposits_savings, 500_000);
}

#[test]
fn invented_or_missing_receipts_cannot_change_the_register() {
    let (mut l, mut b) = start();
    deposit(&mut l, &mut b, 0, Savings);
    let mut fabricated = b.clone();
    fabricated.deposits[0].request.payment.amount += 1;
    reject(&mut l, &fabricated);
    let mut omitted = b.clone();
    omitted.deposits.clear();
    reject(&mut l, &omitted);
    b.private = b.evaluate().expect("candidate").private;
    b.settle = true;
    reject(&mut l, &b);
}

#[test]
fn review_replacement_invalidates_stale_approval() {
    let (mut l, b) = approved();
    let mut changed = b.clone();
    changed.cleared[0] = false;
    reject(&mut l, &changed);
    changed.private.book = l
        .decode::<Register>(b.register.id())
        .expect("live register");
    changed.private.frozen = None;
    changed.settle = false;
    changed.evidence.salt = [99; 32];
    post(&mut l, &changed);
    reject(&mut l, &b);
    changed.private = changed
        .clone()
        .ledger_review()
        .expect("replacement")
        .1
        .private;
    changed.settle = true;
    post(&mut l, &changed);
    assert_eq!(totals(&l).deposits_savings, 0);
}

#[test]
fn closing_summary_requires_a_fresh_review_without_losing_pending_payments() {
    let (mut l, mut b) = approved();
    l.execute(
        &[meta(aid(1)), meta(aid(208)), meta(aid(2))],
        Instruction::PostPeriodSummary {
            label: b.public.month.clone(),
            totals: totals(&l),
        },
    );
    reject(&mut l, &b);
    b.private.book = l.decode(b.register.id()).expect("live register");
    b.private.frozen = None;
    b.settle = false;
    b.public.sacco = l.sacco(aid(1));
    b.public.month = "2027-03".into();
    reject(&mut l, &b);
    b.public.month = "2027-02".into();
    b.evidence.salt = [42; 32];
    post(&mut l, &b);
    b.private = b.clone().ledger_review().expect("renewed review").1.private;
    b.settle = true;
    post(&mut l, &b);
    assert_eq!(totals(&l).deposits_savings, 500_000);
    assert_eq!(l.summary(aid(208)).deposits_savings, 0);
}

#[test]
fn previous_register_layout_upgrades_without_losing_receipts() {
    let (mut l, mut b) = start();
    for n in 0..5 {
        deposit(&mut l, &mut b, n, Savings);
    }
    let bytes = l.raw(b.register.id());
    assert_eq!(bytes.len(), 161);
    let old: [u8; 160] = bytes[..160].try_into().expect("four unversioned histories");
    l.put(b.register.id(), &old);
    post(&mut l, &b);
    let book: Register = l.decode(b.register.id()).expect("upgraded");
    assert_eq!(book.position().expect("checkpoint").cutoff, [5, 0, 0, 0]);
    b.private = b.evaluate().expect("freeze").private;
    b.settle = true;
    post(&mut l, &b);
    assert_eq!(totals(&l).deposits_savings, 500_000);
}
