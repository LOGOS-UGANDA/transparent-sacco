//! Synthetic grouped reporting experiment only. No wallet submission route.
#![no_main]
use nssa_core::program::{Plan, PlanInput};
use sacco_ledger_program::core::{
    codec::{decode, encode},
    transition::register::{
        anchor_id, commitment, digest,
        savings::grouped::{slot, Request, Update, KINDS},
    },
};

risc0_zkvm::guest::entry!(main);
fn main() {
    nssa_core::program::run_program(plan, apply);
}

fn plan(input: &PlanInput, request: Request) -> Plan {
    let [private, anchor, public, savings, shares, disbursed, repaid, first, second] =
        input.accounts.as_slice()
    else {
        panic!("wrong account count")
    };
    let program = input.self_account_id;
    let sacco = request.sacco();
    let register = request.register.id();
    assert!(
        input.caller_account_id.is_none()
            && request.program == program
            && private.account_id == register
            && public.account_id == sacco
            && anchor.account_id == anchor_id(program, sacco)
            && first.account_id == request.people.preparer
            && second.account_id == request.people.reviewer,
        "unexpected account"
    );
    for (i, a) in input.accounts.iter().enumerate() {
        assert!(
            a.program_account_id == program
                && a.is_authorized == matches!(i, 0 | 7 | 8)
                && !input.accounts[..i]
                    .iter()
                    .any(|b| a.account_id == b.account_id),
            "invalid role"
        );
    }
    let next = request.evaluate().expect("review failed");
    let update = Update {
        opening: digest(&encode(&request.public)),
        settle: request.settle,
        increases: next
            .reports
            .each_ref()
            .map(|r| r.as_ref().map(|v| v.increase)),
    };
    let mut p = Plan::new(input);
    p.effect(
        private,
        &(
            0u8,
            encode(&(digest(&encode(&request.private)), next.private)),
        ),
    );
    p.effect(anchor, &(1u8, commitment(sacco, register).to_vec()));
    p.effect(public, &(2u8, encode(&update)));
    for (i, target) in [savings, shares, disbursed, repaid].into_iter().enumerate() {
        let number = request.public.numbers[i].checked_add(1).expect("sequence");
        assert!(
            target.account_id == slot(program, sacco, KINDS[i], number),
            "wrong report address"
        );
        if let Some(report) = &next.reports[i] {
            p.effect(target, &(3u8, encode(report)));
        }
    }
    p
}

fn apply((kind, data): (u8, Vec<u8>), pre: &[u8]) -> Option<Vec<u8>> {
    match kind {
        0 => {
            let (opening, post) = data.split_at(32);
            assert!(opening == digest(pre), "private state changed");
            Some(post.to_vec())
        }
        1 => {
            assert!(pre == data, "register link changed");
            None
        }
        2 => {
            let update: Update = decode(&data).expect("public update");
            let live = decode(pre).expect("public position");
            let next = update.apply(live).expect("public state changed");
            if update.settle {
                Some(encode(&next))
            } else {
                None
            }
        }
        3 => {
            assert!(pre.is_empty(), "report already exists");
            Some(data)
        }
        _ => panic!("unexpected effect"),
    }
}
