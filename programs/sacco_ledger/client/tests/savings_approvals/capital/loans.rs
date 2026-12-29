use super::*;
use sacco_ledger_core::transition::register::{
    savings::grouped::Update, DisbursementEntry, RepaymentEntry, Transfer,
};

fn issue(b: &mut Batch, n: u8) {
    b.disbursements.push(DisbursementEntry {
        sacco: b.sacco(),
        member: id(80 + n % 5),
        loan: id(100 + n),
        receipt: id(120 + n),
        recorder: signer(2),
        category_number: u64::from(n) + 1,
        transfer: Transfer {
            request_id: [n + 10; 32],
            provider: "MTN".into(),
            destination: "OUT".into(),
            reference: format!("LOAN-{n}"),
            principal: [100, 120, 80, 110, 90][usize::from(n % 5)] * 1000,
        },
    });
}
fn repay(b: &mut Batch, n: u8) {
    let k = b.repayments.len() as u8;
    b.repayments.push(RepaymentEntry {
        sacco: b.sacco(),
        member: id(80 + n % 5),
        loan: id(100 + n),
        receipt: id(140 + k),
        recorder: signer(2),
        category_number: u64::from(k) + 1,
        request_id: [k + 60; 32],
        provider: "MTN".into(),
        destination: "COOP".into(),
        reference: format!("PAID-{k}"),
        amount: [20, 24, 16, 22, 18][usize::from(n % 5)] * 1000,
    });
}
fn ready() -> Batch {
    let mut b = fixture(id(1));
    for n in 0..5 {
        issue(&mut b, n);
        repay(&mut b, n);
    }
    b
}

pub(super) fn all_categories() -> Batch {
    let mut b = ready();
    five(&mut b, Savings);
    five(&mut b, ShareCapital);
    b
}

#[test]
fn reject_reuse_across_the_shared_register() {
    let b = all_categories();
    assert!(b.evaluate().is_ok());
    let mut copy = b.clone();
    copy.repayments[0].reference = copy.deposits[0].request.payment.reference.clone();
    assert!(copy.evaluate().is_err());
    let mut copy = b.clone();
    copy.disbursements[0].receipt = copy.deposits[5].request.receipt;
    assert!(copy.evaluate().is_err());
    let mut copy = b.clone();
    copy.repayments[0].request_id = copy.deposits[5].request.id;
    assert!(copy.evaluate().is_err());
    let mut locked = frozen(b);
    locked.cleared[3] = false;
    assert!(locked.evaluate().is_err());
    locked.cleared[3] = true;
    locked.deposits.remove(0);
    assert!(locked.evaluate().is_err());
}

#[test]
fn independent_clearances_with_paired_loans() {
    for mask in 0u8..16 {
        let mut b = all_categories();
        let allowed = std::array::from_fn(|i| mask & (1 << i) != 0);
        b.cleared = allowed;
        let out = frozen(b).evaluate().expect("review at one cutoff");
        let paired = allowed[2] && allowed[3];
        let published = [allowed[0], allowed[1], paired, paired];
        assert_eq!(out.reports.map(|r| r.is_some()), published);
        assert_eq!(
            out.private.through,
            published.map(|yes| if yes { 5 } else { 0 })
        );
        assert_eq!(out.public.numbers, published.map(u64::from));
    }
}

#[test]
#[ignore = "uses the isolated grouped guest and development prover"]
fn unified_four_category_settlement() {
    let mut p = Pilot::new();
    let quiet = [None; 4];
    let group = Some(500_000);
    let paid = Some(100_000);
    five(&mut p.batch, Savings);
    five(&mut p.batch, ShareCapital);
    for n in 0..5 {
        issue(&mut p.batch, n);
        repay(&mut p.batch, n);
    }
    p.batch.cleared = [true, false, true, false];
    p.step(quiet);
    // The next four groups arrive after approval. None belong in this release.
    five(&mut p.batch, Savings);
    p.step([group, None, None, None]);
    assert_eq!(p.batch.private.through, [5, 0, 0, 0]);
    p.batch.cleared = [false, true, true, true];
    p.step(quiet);
    five(&mut p.batch, ShareCapital);
    for n in 5..10 {
        issue(&mut p.batch, n);
        repay(&mut p.batch, n);
    }
    p.step([None, group, group, paid]);
    assert_eq!(p.batch.private.through, [5; 4]);
    p.batch.cleared = [true; 4];
    p.batch.evidence.safe_to_disclose = false;
    p.step(quiet);
    p.step(quiet);
    assert_eq!(p.batch.private.through, [5; 4]);
    assert_eq!(p.batch.public.numbers, [1; 4]);
    p.batch.evidence.safe_to_disclose = true;
    p.step(quiet);
    p.step([group, group, group, paid]);
    assert_eq!(p.batch.private.through, [10; 4]);
    assert_eq!(p.batch.public.numbers, [2; 4]);
    let s = &p.batch.public.sacco;
    assert_eq!(
        [
            s.total_deposits_savings,
            s.total_deposits_share_capital,
            s.total_loans_disbursed,
            s.total_loans_repaid
        ],
        [1_000_000, 1_000_000, 1_000_000, 200_000]
    );
    assert_eq!(p.batch.public.month, "2027-05");
    p.step(quiet);
    p.step(quiet);
    assert_eq!(p.batch.public.numbers, [2; 4]);
}

#[test]
fn either_side_can_hold_both() {
    for i in 0..2 {
        let mut b = ready();
        b.cleared[i + 2] = false;
        let held = frozen(b).evaluate().expect("hold");
        assert_eq!(held.private.through, [0; 4]);
        assert!(held.reports.iter().all(Option::is_none));
    }
    let mut b = ready();
    b.disbursements[0].transfer.principal = 400_000;
    assert_eq!(
        frozen(b)
            .evaluate()
            .expect("hold concentrated disbursements")
            .private
            .through,
        [0; 4]
    );
    let mut b = ready();
    repay(&mut b, 0);
    b.repayments[5].amount = 60_000;
    assert_eq!(
        frozen(b)
            .evaluate()
            .expect("combine repayments by member")
            .private
            .through,
        [0; 4]
    );
    let mut b = ready();
    b.disbursements[0].member = id(81);
    b.repayments[0].member = id(81);
    assert_eq!(
        frozen(b)
            .evaluate()
            .expect("count distinct borrowers")
            .private
            .through,
        [0; 4]
    );
}

#[test]
fn inconsistent_or_reused_loan_receipts_fail() {
    let b = ready();
    let invalid = |change: fn(&mut Batch)| {
        let mut copy = b.clone();
        change(&mut copy);
        assert!(copy.evaluate().is_err());
    };
    invalid(|x| x.repayments[0].member = id(81));
    invalid(|x| x.repayments[0].loan = id(99));
    invalid(|x| x.disbursements[0].loan = id(101));
    invalid(|x| x.repayments[0].receipt = id(120));
    invalid(|x| x.disbursements[1].transfer.reference = "LOAN-0".into());
    invalid(|x| x.repayments[1].reference = "PAID-0".into());
    invalid(|x| x.repayments[1].request_id = [10; 32]);
    invalid(|x| x.repayments[1].category_number = 1);
    invalid(|x| {
        repay(x, 0);
        x.repayments[5].amount = 80_001;
    });
    invalid(|x| x.repayments[0].recorder = signer(3));
    invalid(|x| x.disbursements[0].recorder = signer(3));
    invalid(|x| x.public.sacco.total_loans_disbursed = 1);
    invalid(|x| x.public.sacco.total_loans_repaid = 1);
    invalid(|x| x.disbursements[0].transfer.principal = u128::MAX);
    let mut locked = frozen(b);
    locked.repayments.pop();
    assert!(locked.evaluate().is_err());
    let mut locked = frozen(ready());
    locked.disbursements[0].transfer.principal += 1;
    assert!(locked.evaluate().is_err());
}

#[test]
fn reject_unpaired_or_negative_public_balance() {
    let b = ready();
    for increases in [[Some(1), None], [None, Some(1)], [Some(1), Some(2)]] {
        let update = Update {
            opening: digest(&encode(&b.public)),
            settle: true,
            increases: [None, None, increases[0], increases[1]],
        };
        assert!(update.apply(b.public.clone()).is_err());
    }
}

#[test]
#[ignore = "uses the isolated grouped guest and development prover"]
fn grouped_loan_settlement() {
    let mut p = Pilot::new();
    let quiet = [None; 4];
    p.step(quiet);
    p.step(quiet);
    for n in 0..5 {
        issue(&mut p.batch, n);
    }
    p.step(quiet);
    for n in 0..2 {
        repay(&mut p.batch, n);
    }
    p.step(quiet);
    p.step(quiet);
    for n in 2..5 {
        repay(&mut p.batch, n);
    }
    p.step(quiet);
    assert_eq!(p.batch.private.through, [0; 4]);
    p.batch.evidence.safe_to_disclose = false;
    p.step(quiet);
    p.step(quiet);
    assert_eq!(p.batch.public.numbers, [0; 4]);
    p.batch.evidence.safe_to_disclose = true;
    p.step(quiet);
    issue(&mut p.batch, 5);
    repay(&mut p.batch, 5);
    p.step([None, None, Some(500_000), Some(100_000)]);
    assert_eq!(p.batch.private.through, [0, 0, 5, 5]);
    for n in 6..10 {
        issue(&mut p.batch, n);
        repay(&mut p.batch, n);
    }
    p.step(quiet);
    p.step([None, None, Some(500_000), Some(100_000)]);
    assert_eq!(p.batch.private.through, [0, 0, 10, 10]);
    assert_eq!(p.batch.public.numbers, [0, 0, 2, 2]);
    let s = &p.batch.public.sacco;
    assert_eq!(
        s.total_loans_disbursed.checked_sub(s.total_loans_repaid),
        Some(800_000)
    );
}
