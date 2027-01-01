use nssa_core::program::{Plan, PlanInput};
use sacco_ledger_core::{
    codec::{decode, encode},
    effect::Effect,
    transition::register::{
        anchor_id, commitment, digest,
        savings::grouped::{slot, Request, KINDS},
    },
    Sacco,
};

pub(super) fn plan(input: &PlanInput, plan: &mut Plan, data: &[u8]) {
    let [register, anchor, public, savings, shares, issued, repaid, preparer, reviewer] =
        input.accounts.as_slice()
    else {
        panic!("Expected nine reporting roles")
    };
    let request: Request = decode(data).expect("Invalid private report");
    let program = input.self_account_id;
    let sacco = request.sacco();
    assert!(
        input.caller_account_id.is_none()
            && request.program == program
            && register.account_id == request.register.id()
            && public.account_id == sacco
            && anchor.account_id == anchor_id(program, sacco)
            && preparer.account_id == request.people.preparer
            && reviewer.account_id == request.people.reviewer,
        "Invalid reporting accounts"
    );
    for (i, role) in input.accounts.iter().enumerate() {
        assert!(
            role.program_account_id == program
                && role.is_authorized == matches!(i, 0 | 7 | 8)
                && !input.accounts[..i]
                    .iter()
                    .any(|other| other.account_id == role.account_id),
            "Invalid reporting role"
        );
    }
    let opening = digest(&encode(&request.public.sacco));
    let numbers = request.public.numbers;
    let (change, out) = request.ledger_review().expect("Reporting review rejected");
    plan.effect(register, &Effect::ReportingPosition(Box::new(change)));
    plan.effect(
        anchor,
        &Effect::DepositAnchor {
            binding: commitment(sacco, register.account_id),
            enroll: false,
        },
    );
    let increases = out
        .reports
        .each_ref()
        .map(|r| r.as_ref().map(|v| v.increase));
    plan.effect(public, &Effect::GroupedTotals { opening, increases });
    for (i, target) in [savings, shares, issued, repaid].into_iter().enumerate() {
        let n = numbers[i]
            .checked_add(1)
            .expect("Report sequence exhausted");
        assert!(
            target.account_id == slot(program, sacco, KINDS[i], n),
            "Incorrect report address"
        );
        if let Some(report) = &out.reports[i] {
            plan.effect(target, &Effect::GroupedReport(encode(report)));
        }
    }
}

pub(super) fn totals(
    pre: &[u8],
    opening: [u8; 32],
    increases: [Option<u128>; 4],
) -> Option<Vec<u8>> {
    assert!(digest(pre) == opening, "SACCO changed after review");
    let mut live: Sacco = decode(pre).expect("Missing SACCO");
    assert!(
        increases[2].is_some() == increases[3].is_some(),
        "Loan reports must be paired"
    );
    if increases.iter().all(Option::is_none) {
        return None;
    }
    let fields = [
        &mut live.total_deposits_savings,
        &mut live.total_deposits_share_capital,
        &mut live.total_loans_disbursed,
        &mut live.total_loans_repaid,
    ];
    for (total, increase) in fields.into_iter().zip(increases) {
        if let Some(amount) = increase {
            assert!(amount > 0, "Empty release");
            *total = total.checked_add(amount).expect("Total overflow");
        }
    }
    assert!(
        live.total_loans_repaid <= live.total_loans_disbursed,
        "Negative outstanding principal"
    );
    Some(encode(&live))
}
