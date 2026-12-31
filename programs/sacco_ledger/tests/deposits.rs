//! Private deposit enrollment, duplicate protection and private confirmations.
mod support;
use nssa_core::program::{AccountMeta, PlanInput};
use sacco_ledger_core::{
    codec::{decode, encode},
    effect::{Effect, SaccoEffect},
    transition::register::{DepositContextV1, Entry, Register},
    DepositType, Instruction,
};
use support::{
    aid, confirm_call, confirm_roles, confirmation, context, descriptor, instruction, meta, roles,
    verified_sacco, Ledger, PROGRAM,
};

fn prepared() -> Ledger {
    prepared_for(16)
}
fn prepared_for(identity: u8) -> Ledger {
    let mut ledger = Ledger::new();
    verified_sacco(&mut ledger);
    let mut ctx = support::enrollment::enrollment(6, 16, vec![], true);
    ctx.identity = descriptor(identity).id();
    ledger.execute(
        &support::enrollment::accounts(&ctx),
        support::enrollment::call(&ctx),
    );
    ledger
}

fn enroll(ledger: &mut Ledger) -> DepositContextV1 {
    let first = context(7);
    ledger.execute(&roles(&first), instruction(&first));
    let entry: Entry = ledger
        .decode(first.accounts[1].id())
        .expect("pending receipt");
    let mut second = context(8);
    second.history.push(entry);
    second.expected = 2;
    second.enroll = false;
    second
}

fn distinct(ctx: &DepositContextV1) -> Instruction {
    let mut call = instruction(ctx);
    if let Instruction::RecordDeposit { reference, .. } = &mut call {
        *reference = "MPZA-1002".into();
    }
    call
}

fn reject(ledger: &mut Ledger, accounts: [AccountMeta; 6], call: Instruction) {
    let snapshot = || {
        accounts
            .iter()
            .map(|role| ledger.raw(role.account_id))
            .collect::<Vec<_>>()
    };
    let before = snapshot();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ledger.execute(&accounts, call)
    }));
    assert!(result.is_err(), "must reject");
    let after = accounts
        .iter()
        .map(|role| ledger.raw(role.account_id))
        .collect::<Vec<_>>();
    assert_eq!(before, after);
}

#[test]
fn first_deposit_enrolls_once_without_publishing_amounts() {
    let mut ledger = prepared();
    let public = ledger.raw(aid(1));
    let second = enroll(&mut ledger);
    assert_eq!(ledger.raw(aid(1)), public);
    let entry = &second.history[0];
    assert_eq!(entry.category_number, 1);
    assert_eq!(entry.request.payment.reference, "MPZA-1001");
    assert_eq!(entry.request.payment.amount, 100_000);
    assert_eq!(ledger.member(descriptor(6).id()).savings_balance, 100_000);
    let mut accounts = roles(&second);
    let binding = ledger.raw(accounts[5].account_id);
    assert_eq!(binding.len(), 32);
    ledger.set_approvers(aid(1), &[aid(2), aid(3)], 1);
    accounts[3] = meta(aid(3));
    ledger.execute(&accounts, distinct(&second));
    assert_eq!(ledger.raw(accounts[5].account_id), binding);
    assert_eq!(ledger.member(descriptor(6).id()).savings_balance, 200_000);
    assert_eq!(ledger.sacco(aid(1)).total_deposits_savings, 0);
    assert_eq!(
        ledger
            .decode::<Entry>(accounts[2].account_id)
            .expect("entry")
            .category_number,
        2
    );
}

#[test]
fn approver_cannot_enroll_and_admin_cannot_replace_or_restart() {
    let mut ledger = prepared();
    ledger.set_approvers(aid(1), &[aid(2), aid(3)], 1);
    let mut ctx = context(7);
    let mut other = roles(&ctx);
    other[3] = meta(aid(3));
    reject(&mut ledger, other, instruction(&ctx));
    ctx.enroll = false;
    reject(&mut ledger, roles(&ctx), instruction(&ctx));
    let mut second = enroll(&mut ledger);
    second.accounts[2] = descriptor(11);
    reject(&mut ledger, roles(&second), distinct(&second));
    second.history.clear();
    second.expected = 1;
    second.enroll = true;
    reject(&mut ledger, roles(&second), distinct(&second));
    let mut third = context(8);
    third.enroll = false;
    let mut substituted = roles(&third);
    substituted[5] = meta(aid(77));
    reject(&mut ledger, substituted, distinct(&third));
}

#[test]
fn lost_response_duplicate_on_second_device_or_omitted_history_rolls_back() {
    let mut ledger = prepared();
    let mut second = enroll(&mut ledger);
    let original = context(7);
    reject(&mut ledger, roles(&original), instruction(&original));
    let book: Register = ledger.decode(second.accounts[2].id()).expect("register");
    assert!(matches!(
        book.check(&second.history, second.history[0].request.clone(), 1),
        Ok(sacco_ledger_core::transition::register::Decision::Replay {
            category_number: 1,
            ..
        })
    ));
    reject(&mut ledger, roles(&second), instruction(&second));
    second.expected = 1;
    reject(&mut ledger, roles(&second), distinct(&second));
    second.expected = 2;
    second.request_id = original.request_id;
    reject(&mut ledger, roles(&second), distinct(&second));
    second.request_id = [8; 32];
    second.history.clear();
    reject(&mut ledger, roles(&second), distinct(&second));
    assert_eq!(ledger.member(descriptor(6).id()).savings_balance, 100_000);
}

#[test]
fn private_signers_role_binding_and_governance_are_mandatory() {
    let mut ledger = prepared();
    let ctx = context(7);
    for i in [1, 2, 3, 4] {
        let mut accounts = roles(&ctx);
        accounts[i].is_authorized = false;
        reject(&mut ledger, accounts, instruction(&ctx));
    }
    for i in [1, 2, 3, 4, 5] {
        let mut accounts = roles(&ctx);
        accounts[i] = meta(aid(33));
        reject(&mut ledger, accounts, instruction(&ctx));
    }
    let mut foreign = roles(&ctx);
    foreign[4].program_account_id = aid(99);
    reject(&mut ledger, foreign, instruction(&ctx));
    let mut state = ledger.sacco(aid(1));
    state.is_verified = false;
    ledger.put(aid(1), &state);
    reject(&mut ledger, roles(&ctx), instruction(&ctx));
}

#[test]
fn invalid_member_self_credit_overflow_and_empty_reference_roll_back() {
    let mut ledger = prepared();
    let ctx = context(7);
    let id = ctx.accounts[0].id();
    let original = ledger.member(id);
    for i in 0..4 {
        let mut member = original.clone();
        match i {
            0 => member.identity = aid(2),
            1 => member.sacco_id = aid(88),
            2 => member.savings_balance = u128::MAX,
            _ => member.loan_ids = vec![aid(4); 10],
        }
        ledger.put(id, &member);
        reject(&mut ledger, roles(&ctx), instruction(&ctx));
    }
    ledger.put(id, &original);
    let mut call = instruction(&ctx);
    if let Instruction::RecordDeposit { reference, .. } = &mut call {
        reference.clear();
    }
    reject(&mut ledger, roles(&ctx), call);
}

#[test]
fn independent_category_sequences_share_one_duplicate_guard() {
    let mut ledger = prepared();
    let mut second = enroll(&mut ledger);
    second.expected = 1;
    for duplicate in [true, false] {
        let mut call = if duplicate {
            instruction(&second)
        } else {
            distinct(&second)
        };
        if let Instruction::RecordDeposit { deposit_type, .. } = &mut call {
            *deposit_type = DepositType::ShareCapital;
        }
        if duplicate {
            reject(&mut ledger, roles(&second), call);
        } else {
            ledger.execute(&roles(&second), call);
        }
    }
    let member = ledger.member(descriptor(6).id());
    assert_eq!(
        (member.savings_balance, member.share_capital_balance),
        (100_000, 100_000)
    );
    assert_eq!(ledger.sacco(aid(1)).total_deposits_share_capital, 0);
}

#[test]
fn planner_public_effects_contain_only_authorization_and_binding() {
    let ctx = context(7);
    let accounts = roles(&ctx);
    let call = instruction(&ctx);
    let input = PlanInput {
        self_account_id: PROGRAM,
        caller_account_id: None,
        accounts: accounts.to_vec(),
        instruction_data: encode(&call),
    };
    let plan = sacco_ledger_program::plan(&input, call);
    let mut public = vec![];
    for effect in &plan.output().effects {
        if [0, 3, 5]
            .iter()
            .any(|&i| accounts[i].account_id == effect.selector.account_id)
        {
            public.push(decode::<Effect>(&effect.data).expect("effect"));
        }
    }
    assert!(
        matches!(public.as_slice(),[Effect::Sacco(SaccoEffect::RecordDeposit{recorder,enroll:true}), Effect::DepositAnchor{enroll:true,..}] if *recorder==aid(2))
    );
    let legacy = encode(&(
        6u8,
        aid(6),
        100_000u128,
        DepositType::Savings,
        String::from("MPZA-1001"),
    ));
    assert!(decode::<Instruction>(&legacy).is_err());
}

fn deny_confirmation(ledger: &mut Ledger, roles: Vec<AccountMeta>, call: Instruction) {
    let snapshot = |ledger: &Ledger| {
        roles
            .iter()
            .map(|a| ledger.raw(a.account_id))
            .collect::<Vec<_>>()
    };
    let before = snapshot(ledger);
    assert!(std::panic::catch_unwind(
        std::panic::AssertUnwindSafe(|| ledger.execute(&roles, call))
    )
    .is_err());
    assert_eq!(snapshot(ledger), before);
}

#[test]
fn confirmation_preserves_balance_public_totals_history_and_duplicate_protection() {
    let mut ledger = prepared();
    let mut next = enroll(&mut ledger);
    let original = next.history[0].clone();
    let ctx = confirmation(original.confirmation_digest());
    let unchanged = [
        aid(1),
        descriptor(6).id(),
        descriptor(9).id(),
        roles(&next)[5].account_id,
    ];
    let before = unchanged.map(|id| ledger.raw(id));
    ledger.execute(&confirm_roles(&ctx), confirm_call(&ctx));
    let confirmed: Entry = ledger
        .decode(descriptor(7).id())
        .expect("confirmed receipt");
    assert!(confirmed.request.payment.confirmed_by_member);
    assert_eq!(confirmed.acceptance(), original);
    assert_eq!(unchanged.map(|id| ledger.raw(id)), before);
    next.history[0] = confirmed.acceptance();
    reject(&mut ledger, roles(&next), instruction(&next));
    ledger.execute(&roles(&next), distinct(&next));
    assert_eq!(ledger.member(descriptor(6).id()).savings_balance, 200_000);
}

#[test]
fn private_confirmation_rejects_a_second_confirmation() {
    let mut ledger = prepared();
    let entry = enroll(&mut ledger).history.remove(0);
    let ctx = confirmation(entry.confirmation_digest());
    ledger.execute(&confirm_roles(&ctx), confirm_call(&ctx));
    deny_confirmation(&mut ledger, confirm_roles(&ctx), confirm_call(&ctx));
    // A fresh digest would pass the content check. The confirmed bit must still block it.
    let post: Entry = ledger.decode(descriptor(7).id()).expect("receipt");
    let fresh = confirmation(post.confirmation_digest());
    deny_confirmation(&mut ledger, confirm_roles(&fresh), confirm_call(&fresh));
}

#[test]
fn only_registered_identity_can_confirm_even_when_member_account_signs() {
    let mut ledger = prepared();
    let entry = enroll(&mut ledger).history.remove(0);
    for tag in [6, 7, 17] {
        let mut ctx = confirmation(entry.confirmation_digest());
        ctx.accounts[2] = descriptor(tag);
        deny_confirmation(&mut ledger, confirm_roles(&ctx), confirm_call(&ctx));
    }
}

#[test]
fn same_private_member_and_identity_requires_only_one_mention() {
    let mut ledger = prepared_for(6);
    let entry = enroll(&mut ledger).history.remove(0);
    let mut ctx = confirmation(entry.confirmation_digest());
    ctx.accounts[2] = descriptor(6);
    let roles = confirm_roles(&ctx);
    assert_eq!(roles.len(), 2);
    ledger.execute(&roles, confirm_call(&ctx));
    assert!(
        ledger
            .decode::<Entry>(descriptor(7).id())
            .expect("receipt")
            .request
            .payment
            .confirmed_by_member
    );
}

#[test]
fn reject_unsigned_foreign_missing_reordered_and_indirect_confirmations() {
    let mut ledger = prepared();
    let entry = enroll(&mut ledger).history.remove(0);
    let ctx = confirmation(entry.confirmation_digest());
    for i in 0..3 {
        let mut roles = confirm_roles(&ctx);
        roles[i].is_authorized = false;
        deny_confirmation(&mut ledger, roles, confirm_call(&ctx));
        let mut roles = confirm_roles(&ctx);
        roles[i].program_account_id = aid(99);
        deny_confirmation(&mut ledger, roles, confirm_call(&ctx));
        let mut roles = confirm_roles(&ctx);
        roles.remove(i);
        deny_confirmation(&mut ledger, roles, confirm_call(&ctx));
    }
    let mut roles = confirm_roles(&ctx);
    roles.swap(0, 1);
    deny_confirmation(&mut ledger, roles, confirm_call(&ctx));
    let input = PlanInput {
        self_account_id: PROGRAM,
        caller_account_id: Some(aid(8)),
        accounts: confirm_roles(&ctx),
        instruction_data: encode(&confirm_call(&ctx)),
    };
    assert!(
        std::panic::catch_unwind(|| sacco_ledger_program::plan(&input, confirm_call(&ctx)))
            .is_err()
    );
}

#[test]
fn reject_substituted_accounts_other_sacco_wrong_approval_and_legacy_receipts() {
    let mut ledger = prepared();
    let entry = enroll(&mut ledger).history.remove(0);
    let ctx = confirmation(entry.confirmation_digest());
    let mut other = ctx.clone();
    other.sacco = aid(99);
    deny_confirmation(&mut ledger, confirm_roles(&other), confirm_call(&other));
    let mut other = ctx.clone();
    other.expected = [0; 32];
    deny_confirmation(&mut ledger, confirm_roles(&other), confirm_call(&other));
    let mut other = ctx.clone();
    other.accounts[0] = descriptor(8);
    ledger.put(descriptor(8).id(), &entry);
    deny_confirmation(&mut ledger, confirm_roles(&other), confirm_call(&other));
    let mut other = ctx.clone();
    other.accounts[1] = descriptor(8);
    let member = ledger.member(descriptor(6).id());
    ledger.put(descriptor(8).id(), &member);
    deny_confirmation(&mut ledger, confirm_roles(&other), confirm_call(&other));
    let mut foreign = entry.clone();
    foreign.request.payment.sacco_id = aid(99);
    ledger.put(descriptor(7).id(), &foreign);
    let other = confirmation(foreign.confirmation_digest());
    deny_confirmation(&mut ledger, confirm_roles(&other), confirm_call(&other));
    ledger.put(descriptor(7).id(), &entry.request.payment);
    deny_confirmation(&mut ledger, confirm_roles(&ctx), confirm_call(&ctx));
    assert!(decode::<Instruction>(&[7]).is_err());
}

#[test]
fn public_officer_cannot_record_a_deposit_for_their_private_member_account() {
    let mut ledger = Ledger::new();
    verified_sacco(&mut ledger);
    let mut member = support::enrollment::enrollment(6, 16, vec![], true);
    member.identity = descriptor(16).id();
    member.officer = Some(aid(250));
    assert_ne!(member.identity, aid(250));
    assert_ne!(member.member.id(), aid(250));
    ledger.execute(
        &support::enrollment::accounts(&member),
        support::enrollment::call(&member),
    );
    let ctx = enroll(&mut ledger);
    let mut accounts = roles(&ctx);
    accounts[3] = meta(aid(250));
    reject(&mut ledger, accounts, distinct(&ctx));
    assert_eq!(ledger.member(member.member.id()).savings_balance, 100_000);
    ledger.execute(&roles(&ctx), distinct(&ctx));
    assert_eq!(ledger.member(member.member.id()).savings_balance, 200_000);
}
