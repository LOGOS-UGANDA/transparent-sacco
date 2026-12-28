//! SACCO registration, verification and role composition.

mod support;

use nssa_core::{account::AccountId, program::AccountMeta};
use sacco_ledger_core::transition::roster::{EnrollmentV1, Roster};
use sacco_ledger_core::Instruction;
use support::enrollment::{accounts, call, enrollment};
use support::{aid, meta, unsigned, Ledger};

fn registered(ledger: &mut Ledger) -> (AccountId, AccountId) {
    let (sacco, admin) = (aid(1), aid(2));
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::RegisterSacco {
            name: "Kampala Traders SACCO".into(),
            registration_number: "UG-SACCO-001".into(),
            treasury: aid(9),
        },
    );
    (sacco, admin)
}

#[test]
fn register_sacco_records_admin_and_defaults() {
    let (sacco, admin) = (aid(1), aid(2));
    let mut ledger = Ledger::new();
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::RegisterSacco {
            name: "Kampala Traders SACCO".into(),
            registration_number: "UG-SACCO-001".into(),
            treasury: aid(9),
        },
    );
    let registered = ledger.sacco(sacco);
    assert_eq!(registered.admin, admin);
    assert_eq!(registered.treasury, aid(9));
    assert_eq!(registered.required_approvals, 1);
    assert_eq!(registered.approvers, vec![admin]);
    assert!(registered.is_active);
    assert!(!registered.is_verified);
    assert_eq!(registered.total_deposits_savings, 0);
}

#[test]
#[should_panic(expected = "Sacco name must not be empty")]
fn register_sacco_rejects_empty_name() {
    let mut ledger = Ledger::new();
    ledger.execute(
        &[meta(aid(1)), meta(aid(2))],
        Instruction::RegisterSacco {
            name: String::new(),
            registration_number: "UG-SACCO-001".into(),
            treasury: aid(9),
        },
    );
}

#[test]
#[should_panic(expected = "Admin must authorize")]
fn an_unsigned_signer_is_refused() {
    let mut ledger = Ledger::new();
    ledger.execute(
        &[meta(aid(1)), unsigned(aid(2))],
        Instruction::RegisterSacco {
            name: "Kampala Traders SACCO".into(),
            registration_number: "UG-SACCO-001".into(),
            treasury: aid(9),
        },
    );
}

#[test]
#[should_panic(expected = "names the shard of")]
fn a_foreign_shard_is_refused() {
    let mut ledger = Ledger::new();
    ledger.execute(
        &[support::foreign(aid(1)), meta(aid(2))],
        Instruction::RegisterSacco {
            name: "Kampala Traders SACCO".into(),
            registration_number: "UG-SACCO-001".into(),
            treasury: aid(9),
        },
    );
}

#[test]
fn verify_sacco_by_admin() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    for approver in [aid(3), aid(4)] {
        ledger.execute(
            &[meta(sacco), meta(admin)],
            Instruction::AddApprover { approver },
        );
    }
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::SetRequiredApprovals {
            required_approvals: 2,
        },
    );
    ledger.execute(&[meta(sacco), meta(admin)], Instruction::VerifySacco);
    assert!(ledger.sacco(sacco).is_verified);
}

#[test]
#[should_panic(expected = "Approval threshold must be at least 2 before verification")]
fn verify_sacco_requires_a_multi_approver_threshold() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    ledger.execute(&[meta(sacco), meta(admin)], Instruction::VerifySacco);
}

#[test]
#[should_panic(expected = "Only the SACCO admin can verify in v1")]
fn verify_sacco_requires_admin() {
    let mut ledger = Ledger::new();
    let (sacco, _admin) = registered(&mut ledger);
    ledger.execute(&[meta(sacco), meta(aid(3))], Instruction::VerifySacco);
}

#[test]
fn add_approver_admin_only() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::AddApprover { approver: aid(3) },
    );
    assert!(ledger.sacco(sacco).approvers.contains(&aid(3)));
}

#[test]
fn admin_can_set_threshold_within_approver_count() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::AddApprover { approver: aid(3) },
    );
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::AddApprover { approver: aid(4) },
    );
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::SetRequiredApprovals {
            required_approvals: 2,
        },
    );
    assert_eq!(ledger.sacco(sacco).required_approvals, 2);
}

#[test]
#[should_panic(expected = "Only the SACCO admin can set approvals")]
fn only_admin_can_change_approval_threshold() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::AddApprover { approver: aid(3) },
    );
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::AddApprover { approver: aid(4) },
    );
    ledger.execute(
        &[meta(sacco), meta(aid(3))],
        Instruction::SetRequiredApprovals {
            required_approvals: 2,
        },
    );
}

#[test]
#[should_panic(expected = "Threshold must be between 2 and one less than the approver count")]
fn threshold_cannot_exceed_approver_count() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::SetRequiredApprovals {
            required_approvals: 2,
        },
    );
}

#[test]
#[should_panic(expected = "Threshold must be between 2 and one less than the approver count")]
fn configured_threshold_must_have_multiple_approvers() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    for approver in [aid(3), aid(4)] {
        ledger.execute(
            &[meta(sacco), meta(admin)],
            Instruction::AddApprover { approver },
        );
    }
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::SetRequiredApprovals {
            required_approvals: 1,
        },
    );
}

#[test]
#[should_panic(expected = "Approver limit reached")]
fn approver_list_has_a_fixed_limit() {
    let mut ledger = Ledger::new();
    let (sacco_id, admin) = registered(&mut ledger);
    let mut sacco = ledger.sacco(sacco_id);
    sacco.approvers = vec![aid(2); sacco_ledger_core::MAX_APPROVERS];
    ledger.put(sacco_id, &sacco);
    ledger.execute(
        &[meta(sacco_id), meta(admin)],
        Instruction::AddApprover { approver: aid(3) },
    );
}

#[test]
#[should_panic(expected = "Member limit reached")]
fn member_list_has_a_fixed_limit() {
    let mut ledger = Ledger::new();
    let (sacco, _) = registered(&mut ledger);
    let mut state = ledger.sacco(sacco);
    state.member_ids = vec![aid(10); sacco_ledger_core::MAX_SACCO_MEMBERS];
    let ctx = enrollment(6, 16, state.member_ids.clone(), true);
    ledger.put(sacco, &state);
    ledger.execute(&accounts(&ctx), call(&ctx));
}

#[test]
#[should_panic(expected = "Duplicate deposit role")]
fn one_account_cannot_fill_two_effected_roles() {
    let mut ledger = Ledger::new();
    let ctx = support::context(7);
    let mut accounts = support::roles(&ctx);
    accounts[1] = accounts[0].clone();
    ledger.execute(&accounts, support::instruction(&ctx));
}

#[test]
#[should_panic(expected = "Approver already registered")]
fn add_approver_rejects_duplicate() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::AddApprover { approver: admin },
    );
}

#[test]
fn add_supervisor_admin_only() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::AddSupervisor { supervisor: aid(4) },
    );
    assert!(ledger.sacco(sacco).supervisory_committee.contains(&aid(4)));
}

#[test]
#[should_panic(expected = "Approvers cannot also sit on the Supervisory Committee")]
fn add_supervisor_rejects_current_approver() {
    let mut ledger = Ledger::new();
    let (sacco, admin) = registered(&mut ledger);
    ledger.execute(
        &[meta(sacco), meta(admin)],
        Instruction::AddSupervisor { supervisor: admin },
    );
}

#[test]
fn private_registration_preserves_public_state_and_adds_two_members() {
    let mut ledger = Ledger::new();
    let (sacco, _) = registered(&mut ledger);
    let public = ledger.raw(sacco);
    let first = enrollment(6, 16, vec![], true);
    let second = enrollment(7, 17, vec![aid(16)], false);
    ledger.execute(&accounts(&first), call(&first));
    let binding = ledger.raw(accounts(&first)[4].account_id);
    ledger.execute(&accounts(&second), call(&second));
    assert_eq!(ledger.raw(sacco), public);
    assert_eq!(ledger.raw(accounts(&first)[4].account_id), binding);
    assert_eq!(binding.len(), 32);
    let roster: Roster = ledger.decode(first.roster.id()).expect("private roster");
    assert_eq!(roster.count, 2);
    for ctx in [&first, &second] {
        let m = ledger.member(ctx.member.id());
        assert_eq!((m.sacco_id, m.identity), (sacco, ctx.identity));
        assert_eq!((m.savings_balance, m.share_capital_balance), (0, 0));
        assert!(m.loan_ids.is_empty());
    }
}

fn reject(ledger: &mut Ledger, roles: [AccountMeta; 5], ctx: &EnrollmentV1) {
    let before = roles.clone().map(|role| ledger.raw(role.account_id));
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ledger.execute(&roles, call(ctx))
    }));
    assert!(failed.is_err());
    assert_eq!(roles.map(|role| ledger.raw(role.account_id)), before);
}

#[test]
fn duplicate_stale_or_restarted_roster_cannot_create_another_member() {
    let mut ledger = Ledger::new();
    registered(&mut ledger);
    let first = enrollment(6, 16, vec![], true);
    ledger.execute(&accounts(&first), call(&first));
    for invalid in [
        enrollment(7, 16, vec![aid(16)], false),
        enrollment(7, 17, vec![], false),
        enrollment(7, 17, vec![aid(99)], false),
        enrollment(6, 17, vec![aid(16)], false),
        enrollment(7, 17, vec![], true),
    ] {
        reject(&mut ledger, accounts(&invalid), &invalid);
    }
    let mut swapped = enrollment(7, 17, vec![aid(16)], false);
    swapped.roster = support::descriptor(22);
    reject(&mut ledger, accounts(&swapped), &swapped);
    assert!(ledger.raw(swapped.member.id()).is_empty());
}

#[test]
fn new_registration_includes_legacy_members_without_republishing_new_ids() {
    let mut ledger = Ledger::new();
    let (sacco, _) = registered(&mut ledger);
    let mut state = ledger.sacco(sacco);
    state.member_ids = vec![aid(16)];
    ledger.put(sacco, &state);
    for invalid in [
        enrollment(7, 17, vec![], true),
        enrollment(7, 16, vec![aid(16)], true),
    ] {
        reject(&mut ledger, accounts(&invalid), &invalid);
    }
    let ctx = enrollment(7, 17, vec![aid(16)], true);
    ledger.execute(&accounts(&ctx), call(&ctx));
    assert_eq!(ledger.sacco(sacco).member_ids, vec![aid(16)]);
    assert_eq!(
        ledger
            .decode::<Roster>(ctx.roster.id())
            .expect("roster")
            .count,
        2
    );
}

#[test]
fn enrollment_rejects_missing_authority_aliases_foreign_shards_and_public_requests() {
    let mut ledger = Ledger::new();
    registered(&mut ledger);
    let ctx = enrollment(6, 16, vec![], true);
    for i in [1, 2, 3] {
        let mut roles = accounts(&ctx);
        roles[i].is_authorized = false;
        reject(&mut ledger, roles, &ctx);
    }
    for i in 0..5 {
        let mut roles = accounts(&ctx);
        roles[i] = meta(aid(88));
        reject(&mut ledger, roles, &ctx);
    }
    let mut roles = accounts(&ctx);
    roles[3] = roles[1].clone();
    reject(&mut ledger, roles, &ctx);
    let mut roles = accounts(&ctx);
    roles[1].program_account_id = aid(99);
    reject(&mut ledger, roles, &ctx);
    let legacy = sacco_ledger_core::codec::encode(&(5u8, aid(6)));
    assert!(sacco_ledger_core::codec::decode::<Instruction>(&legacy).is_err());
}
