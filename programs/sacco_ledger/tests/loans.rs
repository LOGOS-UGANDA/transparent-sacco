//! Loan lifecycle: application, multi-sig approval, disbursement, repayment.

mod support;

use sacco_ledger_core::{Instruction, LoanStatus, MAX_MEMBER_LOANS};
use support::{
    aid,
    application::{call, request, roles},
    applied_loan, approval, approve, descriptor, disbursed_loan, disbursement as payout, meta,
    repayment, two_approver_sacco, Ledger,
};

fn member_id() -> nssa_core::account::AccountId {
    descriptor(6).id()
}
fn loan_id() -> nssa_core::account::AccountId {
    descriptor(10).id()
}

#[test]
fn apply_loan_creates_applied_loan() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    let loan = ledger.loan(loan_id());
    assert_eq!(loan.sacco_id, aid(1));
    assert_eq!(loan.member_id, member_id());
    assert_eq!(loan.applicant, member_id());
    assert_eq!(loan.principal, 200_000);
    assert_eq!(loan.status, LoanStatus::Applied);
    assert_eq!(loan.required_approvals, 2);
    assert!(loan.approvals.is_empty());
    assert!(ledger.member(member_id()).loan_ids.contains(&loan_id()));
}

#[test]
#[should_panic(expected = "Only the member can apply for their loan")]
fn only_member_identity_can_apply_for_its_loan() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    let ctx = request();
    ledger.execute(&roles(&ctx), call(&ctx));
}

#[test]
#[should_panic(expected = "Sacco is not verified")]
fn apply_loan_rejected_for_unverified_sacco() {
    let mut ledger = Ledger::new();
    ledger.execute(
        &[meta(aid(1)), meta(aid(2))],
        Instruction::RegisterSacco {
            name: "Kampala Traders SACCO".into(),
            registration_number: "UG-SACCO-001".into(),
            treasury: aid(9),
        },
    );
    ledger.seed_legacy_member(member_id(), member_id());
    applied_loan(&mut ledger);
}

#[test]
fn approve_loan_reaches_threshold_at_exact_count() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    approve(&mut ledger, aid(1), aid(2));
    assert_eq!(ledger.loan(loan_id()).status, LoanStatus::Applied);
    approve(&mut ledger, aid(1), aid(3));
    assert_eq!(ledger.loan(loan_id()).status, LoanStatus::Approved);
    assert_eq!(ledger.loan(loan_id()).approvals, vec![aid(2), aid(3)]);
}

#[test]
#[should_panic(expected = "Already approved by this approver")]
fn approve_loan_duplicate_approver_rejected() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    approve(&mut ledger, aid(1), aid(2));
    approve(&mut ledger, aid(1), aid(2));
}

#[test]
#[should_panic(expected = "Not a SACCO approver")]
fn approve_loan_non_approver_rejected() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    approve(&mut ledger, aid(1), aid(5));
}

#[test]
fn reject_loan_approver_only() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    ledger.execute(
        &approval::roles(aid(1), aid(2)),
        approval::rejection(&ledger.loan(loan_id()), aid(2)),
    );
    let loan = ledger.loan(loan_id());
    assert_eq!(loan.status, LoanStatus::Rejected);
    assert_eq!(loan.rejectors, vec![aid(2)]);
}

#[test]
fn disburse_loan_records_evidence_and_private_receipt_without_changing_public_totals() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    disbursed_loan(&mut ledger);
    let loan = ledger.loan(loan_id());
    assert_eq!(loan.status, LoanStatus::Disbursed);
    assert_eq!(loan.evidence_cid.as_deref(), Some("bafy-disbursement"));
    assert_eq!(ledger.sacco(aid(1)).total_loans_disbursed, 0);
    let receipt = ledger
        .decode::<sacco_ledger_core::transition::register::DisbursementEntry>(descriptor(11).id())
        .expect("receipt");
    assert_eq!(receipt.transfer.principal, loan.principal);
    assert_eq!(receipt.loan, loan_id());
    assert_eq!(receipt.category_number, 1);
}

#[test]
#[should_panic(expected = "Disbursement evidence must not be empty")]
fn disburse_loan_requires_evidence() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    for approver in [aid(2), aid(3)] {
        approve(&mut ledger, aid(1), approver);
    }
    let mut ctx = payout::request();
    ctx.evidence_cid.clear();
    ledger.execute(&payout::roles(&ctx), payout::call(&ctx));
}

#[test]
#[should_panic(expected = "Loan must be approved before disbursement")]
fn disburse_loan_must_be_approved_first() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    let ctx = payout::request();

    ledger.execute(&payout::roles(&ctx), payout::call(&ctx));
}

#[test]
#[should_panic(expected = "Principal does not match the loan")]
fn disbursement_principal_must_match_the_loan() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    for approver in [aid(2), aid(3)] {
        approve(&mut ledger, aid(1), approver);
    }
    let mut ctx = payout::request();
    ctx.transfer.principal += 1;
    ledger.execute(&payout::roles(&ctx), payout::call(&ctx));
}

#[test]
fn record_repayment_changes_only_private_debt_and_receipt_history() {
    let mut ledger = disbursed();
    let public = ledger.raw(aid(1));
    let before = ledger.raw(member_id());
    let ctx = repayment::request(13, 50_000);
    ledger.execute(&repayment::roles(&ctx), repayment::call(&ctx));
    let loan = ledger.loan(loan_id());
    assert_eq!(loan.repaid_amount, 50_000);
    assert_eq!(loan.principal - loan.repaid_amount, 150_000);
    assert_eq!(loan.status, LoanStatus::Disbursed);
    assert_eq!(ledger.raw(aid(1)), public);
    assert_eq!(ledger.raw(member_id()), before);
    assert_eq!(ledger.sacco(aid(1)).total_loans_repaid, 0);
}

fn disbursed() -> Ledger {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    disbursed_loan(&mut ledger);
    ledger
}

#[test]
#[should_panic(expected = "Repayment exceeds outstanding principal")]
fn record_repayment_rejects_overpay() {
    let mut ledger = disbursed();
    let ctx = repayment::request(13, 200_001);
    ledger.execute(&repayment::roles(&ctx), repayment::call(&ctx));
}

#[test]
#[should_panic(expected = "Loan is not in Disbursed state")]
fn record_repayment_rejects_closed_loan() {
    let mut ledger = disbursed();
    let ctx = repayment::request(13, 200_000);
    ledger.execute(&repayment::roles(&ctx), repayment::call(&ctx));
    let mut next = repayment::request(14, 1);
    next.history
        .push(ledger.decode(ctx.accounts[2].id()).expect("first"));
    next.expected = 2;
    ledger.execute(&repayment::roles(&next), repayment::call(&next));
}

#[test]
#[should_panic(expected = "Applicant cannot approve their own loan")]
fn applicant_cannot_approve_their_own_loan() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    // Make the member an approver so committee authorization passes, then self-approve.
    ledger.set_approvers(aid(1), &[aid(2), aid(3), member_id()], 2);
    applied_loan(&mut ledger);
    approve(&mut ledger, aid(1), member_id());
}

#[test]
#[should_panic(expected = "Loan belongs to a different SACCO")]
fn another_sacco_cannot_approve_this_loan() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    ledger.verified_sacco(aid(20), aid(5));
    ledger.set_approvers(aid(20), &[aid(5)], 1);
    approve(&mut ledger, aid(20), aid(5));
}

#[test]
#[should_panic(expected = "Loan belongs to a different SACCO")]
fn another_sacco_cannot_reject_this_loan() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    ledger.verified_sacco(aid(20), aid(5));
    ledger.set_approvers(aid(20), &[aid(5)], 1);
    ledger.execute(
        &approval::roles(aid(20), aid(5)),
        approval::rejection(&ledger.loan(loan_id()), aid(5)),
    );
}

#[test]
#[should_panic(expected = "Loan belongs to a different SACCO")]
fn another_sacco_cannot_disburse_this_loan() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    applied_loan(&mut ledger);
    for approver in [aid(2), aid(3)] {
        approve(&mut ledger, aid(1), approver);
    }
    ledger.verified_sacco(aid(20), aid(5));
    ledger.set_approvers(aid(20), &[aid(5)], 1);
    let ctx = payout::request();

    let mut roles = payout::roles(&ctx);
    roles[0] = support::unsigned(aid(20));
    roles[3] = meta(aid(5));
    roles[6] = support::unsigned(sacco_ledger_core::transition::register::anchor_id(
        support::PROGRAM,
        aid(20),
    ));
    ledger.execute(&roles, payout::call(&ctx));
}

#[test]
#[should_panic(expected = "Loan belongs to a different SACCO")]
fn another_sacco_cannot_record_repayment_for_this_loan() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    disbursed_loan(&mut ledger);
    ledger.verified_sacco(aid(20), aid(5));
    ledger.set_approvers(aid(20), &[aid(5)], 1);
    let ctx = repayment::request(13, 1);
    let mut roles = repayment::roles(&ctx);
    roles[0] = support::unsigned(aid(20));
    roles[3] = meta(aid(5));
    roles[6] = support::unsigned(sacco_ledger_core::transition::register::anchor_id(
        support::PROGRAM,
        aid(20),
    ));
    ledger.execute(&roles, repayment::call(&ctx));
}

#[test]
#[should_panic(expected = "Member belongs to a different SACCO")]
fn member_cannot_apply_for_a_loan_from_another_sacco() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    ledger.verified_sacco(aid(20), aid(5));
    ledger.set_approvers(aid(20), &[aid(5)], 1);
    let mut ctx = request();
    ctx.applicant = ctx.member.clone();
    ctx.required_approvals = 1;
    let mut accounts = roles(&ctx);
    accounts[0] = meta(aid(20));
    ledger.execute(&accounts, call(&ctx));
}

#[test]
#[should_panic(expected = "Member loan limit reached")]
fn member_loan_list_has_a_fixed_limit() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    let mut member = ledger.member(member_id());
    member.loan_ids = vec![aid(8); MAX_MEMBER_LOANS];
    ledger.put(member_id(), &member);
    applied_loan(&mut ledger);
}

#[test]
#[should_panic(expected = "Approver threshold does not match the SACCO configuration")]
fn loan_threshold_must_match_sacco_configuration() {
    let mut ledger = Ledger::new();
    two_approver_sacco(&mut ledger);
    let mut ctx = request();
    ctx.applicant = ctx.member.clone();
    ctx.required_approvals = 1;
    ledger.execute(&roles(&ctx), call(&ctx));
}

fn registered() -> Ledger {
    registered_with(None)
}

fn registered_with(officer: Option<nssa_core::account::AccountId>) -> Ledger {
    let mut ledger = Ledger::new();
    support::verified_sacco(&mut ledger);
    let mut member = support::enrollment::enrollment(6, 16, vec![], true);
    member.identity = descriptor(16).id();
    member.officer = officer;
    ledger.execute(
        &support::enrollment::accounts(&member),
        support::enrollment::call(&member),
    );
    ledger
}

fn denied(
    ledger: &mut Ledger,
    accounts: Vec<nssa_core::program::AccountMeta>,
    instruction: Instruction,
) {
    let snapshot = |l: &Ledger| {
        accounts
            .iter()
            .map(|a| l.raw(a.account_id))
            .collect::<Vec<_>>()
    };
    let before = snapshot(ledger);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || ledger.execute(&accounts, instruction)
    ))
    .is_err());
    assert_eq!(snapshot(ledger), before);
}

#[test]
fn private_application_records_the_registered_signer_and_preserves_totals() {
    let mut ledger = registered();
    let ctx = request();
    let before = ledger.raw(aid(1));
    let mut member = ledger.member(member_id());
    ledger.execute(&roles(&ctx), call(&ctx));
    member.loan_ids.push(loan_id());
    assert_eq!(ledger.member(member_id()), member);
    assert_eq!(ledger.raw(aid(1)), before);
    let loan = ledger.loan(loan_id());
    assert_eq!(loan.applicant, ctx.applicant.id());
    assert_eq!(loan.principal, ctx.amount);
    assert_eq!(loan.purpose, ctx.purpose);
    assert_eq!(loan.status, LoanStatus::Applied);
    assert_eq!(loan.repaid_amount, 0);
    assert!(loan.approvals.is_empty() && loan.rejectors.is_empty() && loan.evidence_cid.is_none());
    denied(&mut ledger, roles(&ctx), call(&ctx));
}

#[test]
fn application_rejects_substitution_aliases_missing_signatures_and_foreign_shards() {
    let mut ledger = registered();
    let ctx = request();
    for i in 1..4 {
        let mut accounts = roles(&ctx);
        accounts[i].is_authorized = false;
        denied(&mut ledger, accounts, call(&ctx));
        let mut accounts = roles(&ctx);
        accounts[i] = meta(aid(90));
        denied(&mut ledger, accounts, call(&ctx));
        let mut accounts = roles(&ctx);
        accounts.remove(i);
        denied(&mut ledger, accounts, call(&ctx));
    }
    for i in 0..4 {
        let mut accounts = roles(&ctx);
        accounts[i].program_account_id = aid(99);
        denied(&mut ledger, accounts, call(&ctx));
    }
    for tag in [6, 16] {
        let mut other = ctx.clone();
        other.loan = descriptor(tag);
        denied(&mut ledger, roles(&other), call(&other));
    }
    let mut merged = ctx.clone();
    merged.applicant = ctx.member.clone();
    denied(&mut ledger, roles(&merged), call(&merged));
    let mut accounts = roles(&ctx);
    accounts[0] = meta(ctx.applicant.id());
    denied(&mut ledger, accounts, call(&ctx));
}

#[test]
fn invalid_or_occupied_loan_does_not_attach_to_member() {
    let mut ledger = registered();
    for i in 0..4 {
        let mut ctx = request();
        match i {
            0 => ctx.amount = 0,
            1 => ctx.purpose = "   ".into(),
            2 => ctx.evidence_bytes = 0,
            _ => ctx.evidence_bytes = u16::MAX,
        }
        denied(&mut ledger, roles(&ctx), call(&ctx));
    }
    let ctx = request();
    ledger.put(ctx.loan.id(), &42u8);
    denied(&mut ledger, roles(&ctx), call(&ctx));
    assert!(ledger.member(member_id()).loan_ids.is_empty());
}

#[test]
fn application_reserves_space_for_votes_and_evidence_in_bytes() {
    let mut ledger = registered();
    let mut ctx = request();
    // 144 fixed + 101 purpose + 64 votes + 4 length + 46 CID = 359.
    ctx.purpose = format!("{}a", "\u{e9}".repeat(50));
    let mut oversized = ctx.clone();
    oversized.purpose.push('a');
    denied(&mut ledger, roles(&oversized), call(&oversized));
    let mut more_votes = ctx.clone();
    more_votes.required_approvals = 3;
    ledger.set_approvers(aid(1), &[aid(2), aid(3), aid(4), aid(5)], 3);
    denied(&mut ledger, roles(&more_votes), call(&more_votes));
    ledger.set_approvers(aid(1), &[aid(2), aid(3), aid(4)], 2);
    ledger.execute(&roles(&ctx), call(&ctx));
    let mut future = ledger.loan(loan_id());
    future.approvals = vec![aid(2), aid(3)];
    future.evidence_cid = Some("a".repeat(46));
    assert_eq!(sacco_ledger_core::codec::encode(&future).len(), 359);
}

#[test]
fn ninth_private_loan_fails_without_changing_member_or_creating_loan() {
    let mut ledger = registered();
    for tag in 30..38 {
        let mut ctx = request();
        ctx.loan = descriptor(tag);
        ledger.execute(&roles(&ctx), call(&ctx));
    }
    assert_eq!(ledger.raw(member_id()).len(), 357);
    let ctx = request();
    denied(&mut ledger, roles(&ctx), call(&ctx));
    assert!(ledger.raw(loan_id()).is_empty());
}

#[test]
fn inactive_sacco_legacy_encoding_and_indirect_applications_fail() {
    use sacco_ledger_core::codec::{decode, encode};
    let mut ledger = registered();
    let mut sacco = ledger.sacco(aid(1));
    sacco.is_active = false;
    ledger.put(aid(1), &sacco);
    let ctx = request();
    denied(&mut ledger, roles(&ctx), call(&ctx));
    let legacy = encode(&(8u8, ctx.amount, ctx.purpose.clone(), ctx.required_approvals));
    assert!(decode::<Instruction>(&legacy).is_err());
    let input = nssa_core::program::PlanInput {
        self_account_id: support::PROGRAM,
        caller_account_id: Some(aid(99)),
        accounts: roles(&ctx),
        instruction_data: encode(&call(&ctx)),
    };
    assert!(std::panic::catch_unwind(|| sacco_ledger_program::plan(&input, call(&ctx))).is_err());
}

fn pending() -> Ledger {
    let mut ledger = registered();
    let ctx = request();
    ledger.execute(&roles(&ctx), call(&ctx));
    ledger
}

#[test]
fn private_votes_preserve_public_data_and_respect_the_original_threshold() {
    let mut ledger = pending();
    ledger.set_approvers(aid(1), &[aid(2), aid(3), aid(4), aid(5)], 3);
    let public = ledger.raw(aid(1));
    let member = ledger.raw(member_id());
    let mut expected = ledger.loan(loan_id());
    assert_eq!(expected.required_approvals, 2);
    approve(&mut ledger, aid(1), aid(2));
    expected.approvals.push(aid(2));
    assert_eq!(ledger.loan(loan_id()), expected);
    approve(&mut ledger, aid(1), aid(3));
    expected.approvals.push(aid(3));
    expected.status = LoanStatus::Approved;
    assert_eq!(ledger.loan(loan_id()), expected);
    let late = approval::review(&expected, aid(4));
    denied(&mut ledger, approval::roles(aid(1), aid(4)), late);
    assert_eq!(ledger.raw(aid(1)), public);
    assert_eq!(ledger.raw(member_id()), member);
}

#[test]
fn approval_must_match_current_loan_voter_and_reviewed_contents() {
    let mut ledger = pending();
    let loan = ledger.loan(loan_id());
    let stale = approval::review(&loan, aid(250));
    let accounts = approval::roles(aid(1), aid(2));
    denied(&mut ledger, accounts.clone(), stale.clone());
    denied(
        &mut ledger,
        accounts.clone(),
        approval::call(loan.approval_digest(descriptor(11).id(), aid(2))),
    );
    let mut changed = loan.clone();
    changed.principal += 1;
    denied(
        &mut ledger,
        accounts.clone(),
        approval::review(&changed, aid(2)),
    );
    changed = loan.clone();
    changed.purpose.push('!');
    denied(&mut ledger, accounts, approval::review(&changed, aid(2)));
    approve(&mut ledger, aid(1), aid(2));
    denied(&mut ledger, approval::roles(aid(1), aid(250)), stale);
    approve(&mut ledger, aid(1), aid(250));
    assert_eq!(ledger.loan(loan_id()).status, LoanStatus::Approved);
}

#[test]
fn missing_authority_foreign_roles_and_public_or_indirect_votes_fail() {
    use sacco_ledger_core::codec::{decode, encode};
    let mut ledger = pending();
    let loan = ledger.loan(loan_id());
    for call in [
        approval::review(&loan, aid(2)),
        approval::rejection(&loan, aid(2)),
    ] {
        let roles = approval::roles(aid(1), aid(2));
        for slot in [1, 2] {
            let mut a = roles.clone();
            a[slot].is_authorized = false;
            denied(&mut ledger, a, call.clone());
        }
        for slot in 0..3 {
            let mut a = roles.clone();
            a[slot].program_account_id = aid(88);
            denied(&mut ledger, a, call.clone());
            let mut a = roles.clone();
            a.remove(slot);
            denied(&mut ledger, a, call.clone());
        }
        for (left, right) in [(0, 1), (0, 2), (2, 1)] {
            let mut a = roles.clone();
            a[left] = a[right].clone();
            denied(&mut ledger, a, call.clone());
        }
        let mut a = roles.clone();
        a[1] = meta(descriptor(11).id());
        denied(&mut ledger, a, call.clone());
        let input = nssa_core::program::PlanInput {
            self_account_id: support::PROGRAM,
            caller_account_id: Some(aid(99)),
            accounts: roles.clone(),
            instruction_data: encode(&call),
        };
        assert!(std::panic::catch_unwind(|| sacco_ledger_program::plan(&input, call)).is_err());
    }
    assert!(decode::<Instruction>(&[9]).is_err());
    assert!(decode::<Instruction>(&[10]).is_err());
    let roles = approval::roles(aid(1), aid(2));
    denied(
        &mut ledger,
        roles.clone(),
        Instruction::RejectLoan { private_v1: vec![] },
    );
    denied(
        &mut ledger,
        roles,
        Instruction::ApproveLoan { private_v1: vec![] },
    );
}

#[test]
fn both_private_member_and_registered_identity_are_excluded_from_voting() {
    let mut ledger = pending();
    let loan = ledger.loan(loan_id());
    assert_ne!(loan.member_id, loan.applicant);
    ledger.set_approvers(aid(1), &[aid(2), aid(3), loan.member_id, loan.applicant], 2);
    for id in [loan.applicant, loan.member_id] {
        denied(
            &mut ledger,
            approval::roles(aid(1), id),
            approval::rejection(&loan, id),
        );
        denied(
            &mut ledger,
            approval::roles(aid(1), id),
            approval::review(&loan, id),
        );
    }
}

#[test]
fn inactive_unverified_and_removed_committee_members_cannot_authorize_a_vote() {
    let mut ledger = pending();
    let call = approval::review(&ledger.loan(loan_id()), aid(2));
    let rejection = approval::rejection(&ledger.loan(loan_id()), aid(2));
    let original = ledger.sacco(aid(1));
    for i in 0..3 {
        let mut state = original.clone();
        match i {
            0 => state.is_active = false,
            1 => state.is_verified = false,
            _ => state.approvers.retain(|id| *id != aid(2)),
        }
        ledger.put(aid(1), &state);
        denied(
            &mut ledger,
            approval::roles(aid(1), aid(2)),
            rejection.clone(),
        );
        denied(&mut ledger, approval::roles(aid(1), aid(2)), call.clone());
    }
}

#[test]
fn votes_cannot_expand_private_loan_past_its_budget() {
    let mut ledger = pending();
    let mut loan = ledger.loan(loan_id());
    // 328 bytes now, one 32-byte vote would exceed the 359-byte budget.
    loan.purpose = "x".repeat(184);
    ledger.put(loan_id(), &loan);
    assert_eq!(ledger.raw(loan_id()).len(), 328);
    denied(
        &mut ledger,
        approval::roles(aid(1), aid(2)),
        approval::rejection(&loan, aid(2)),
    );
    denied(
        &mut ledger,
        approval::roles(aid(1), aid(2)),
        approval::review(&loan, aid(2)),
    );
}

#[test]
fn rejection_requires_exact_action_loan_voter_and_current_review() {
    let mut ledger = pending();
    let loan = ledger.loan(loan_id());
    let accounts = approval::roles(aid(1), aid(2));
    let stale = approval::rejection(&loan, aid(250));
    let mut changed = loan.clone();
    changed.principal += 1;
    for invalid in [
        approval::reject_call(loan.approval_digest(loan_id(), aid(2))),
        approval::call(loan.rejection_digest(loan_id(), aid(2))),
        approval::reject_call(loan.rejection_digest(descriptor(11).id(), aid(2))),
        stale.clone(),
        approval::rejection(&changed, aid(2)),
    ] {
        denied(&mut ledger, accounts.clone(), invalid);
    }
    approve(&mut ledger, aid(1), aid(2));
    let current = ledger.loan(loan_id());
    denied(&mut ledger, accounts, approval::rejection(&current, aid(2)));
    denied(&mut ledger, approval::roles(aid(1), aid(250)), stale);
    approve(&mut ledger, aid(1), aid(250));
    let approved = ledger.loan(loan_id());
    assert_eq!(approved.status, LoanStatus::Approved);
    denied(
        &mut ledger,
        approval::roles(aid(1), aid(251)),
        approval::rejection(&approved, aid(251)),
    );
}

#[test]
fn one_fresh_rejection_ends_pending_loan_and_preserves_prior_votes_member_and_totals() {
    let mut ledger = pending();
    let public = ledger.raw(aid(1));
    let member = ledger.raw(member_id());
    approve(&mut ledger, aid(1), aid(2));
    let mut expected = ledger.loan(loan_id());
    let vote = approval::rejection(&expected, aid(250));
    let accounts = approval::roles(aid(1), aid(250));
    ledger.execute(&accounts, vote.clone());
    expected.rejectors.push(aid(250));
    expected.status = LoanStatus::Rejected;
    assert_eq!(ledger.loan(loan_id()), expected);
    assert_eq!(expected.approvals, vec![aid(2)]);
    denied(&mut ledger, accounts, vote);
    for late in [
        approval::review(&expected, aid(251)),
        approval::rejection(&expected, aid(251)),
    ] {
        denied(&mut ledger, approval::roles(aid(1), aid(251)), late);
    }
    assert_eq!(ledger.raw(aid(1)), public);
    assert_eq!(ledger.raw(member_id()), member);
}

fn ready_for_payment() -> Ledger {
    let mut ledger = pending();
    for voter in [aid(2), aid(250)] {
        approve(&mut ledger, aid(1), voter);
    }
    ledger
}

#[test]
fn disbursement_requires_all_roles_authority_linked_member_and_exact_approved_record() {
    use sacco_ledger_core::codec::{decode, encode};
    let mut ledger = ready_for_payment();
    let ctx = payout::request();
    let pay = payout::call(&ctx);
    let roles = payout::roles(&ctx);
    for slot in 0..7 {
        let mut accounts = roles.clone();
        accounts[slot].program_account_id = aid(91);
        denied(&mut ledger, accounts, pay.clone());
        let mut accounts = roles.clone();
        accounts.remove(slot);
        denied(&mut ledger, accounts, pay.clone());
        if (1..=5).contains(&slot) {
            let mut accounts = roles.clone();
            accounts[slot].is_authorized = false;
            denied(&mut ledger, accounts, pay.clone());
        }
    }
    for slot in [1, 2, 4, 5, 6] {
        let mut accounts = roles.clone();
        accounts[slot].account_id = descriptor(30).id();
        denied(&mut ledger, accounts, pay.clone());
    }
    let mut duplicate = ctx.clone();
    duplicate.accounts[2] = duplicate.accounts[3].clone();
    denied(
        &mut ledger,
        payout::roles(&duplicate),
        payout::call(&duplicate),
    );
    for voter in [aid(250), aid(77)] {
        let mut accounts = roles.clone();
        accounts[3] = meta(voter);
        denied(&mut ledger, accounts, pay.clone());
    }
    let sacco = ledger.sacco(aid(1));
    for active in [true, false] {
        let mut state = sacco.clone();
        state.is_active = active;
        state.is_verified = !active;
        ledger.put(aid(1), &state);
        denied(&mut ledger, roles.clone(), pay.clone());
    }
    ledger.put(aid(1), &sacco);
    let input = nssa_core::program::PlanInput {
        self_account_id: support::PROGRAM,
        caller_account_id: Some(aid(90)),
        accounts: roles.clone(),
        instruction_data: encode(&pay),
    };
    assert!(std::panic::catch_unwind(|| sacco_ledger_program::plan(&input, pay.clone())).is_err());
    let legacy = encode(&(11u8, "bafy-cid".to_owned(), 200_000u128));
    assert!(decode::<Instruction>(&legacy).is_err());
    denied(
        &mut ledger,
        roles.clone(),
        Instruction::DisburseLoan { private_v1: vec![] },
    );
    let loan = ledger.loan(loan_id());
    for case in 0..5 {
        let mut invalid = loan.clone();
        match case {
            0 => invalid.status = LoanStatus::Rejected,
            1 => invalid.approvals.clear(),
            2 => invalid.approvals[1] = aid(2),
            3 => invalid.repaid_amount = 1,
            _ => invalid.member_id = descriptor(30).id(),
        }
        ledger.put(loan_id(), &invalid);
        denied(&mut ledger, roles.clone(), pay.clone());
    }
    ledger.put(loan_id(), &loan);
    let mut member = ledger.member(member_id());
    member.loan_ids.clear();
    ledger.put(member_id(), &member);
    denied(&mut ledger, roles, pay);
}

#[test]
fn disbursement_checks_actual_private_capacity_and_rolls_back_late_failures() {
    let mut ledger = ready_for_payment();
    let mut ctx = payout::request();
    let roles = payout::roles(&ctx);
    for case in 0..7 {
        let mut invalid = ctx.clone();
        match case {
            0 => invalid.evidence_cid = "   ".into(),
            1 => invalid.transfer.destination.clear(),
            2 => invalid.transfer.provider = "bank".into(),
            3 => invalid.transfer.reference = "x".repeat(360),
            4 => invalid.transfer.request_id = [0; 32],
            5 => invalid.expected = 2,
            _ => invalid.enroll = false,
        }
        denied(&mut ledger, roles.clone(), payout::call(&invalid));
    }
    let room = 359 - ledger.raw(loan_id()).len() - 4;
    ctx.evidence_cid = "x".repeat(room + 1);
    denied(&mut ledger, roles.clone(), payout::call(&ctx));
    ctx.evidence_cid.pop();
    let public = ledger.raw(aid(1));
    let member = ledger.raw(member_id());
    ledger.execute(&roles, payout::call(&ctx));
    assert_eq!(ledger.raw(loan_id()).len(), 359);
    assert_eq!(ledger.raw(aid(1)), public);
    assert_eq!(ledger.raw(member_id()), member);
    denied(&mut ledger, roles, payout::call(&ctx));
    // Retry with a fresh receipt and transfer cannot pay the same loan twice.
    ctx.enroll = false;
    ctx.expected = 2;
    ctx.history
        .push(ledger.decode(descriptor(11).id()).expect("first"));
    ctx.accounts[2] = descriptor(13);
    ctx.transfer.request_id = [13; 32];
    ctx.transfer.reference = "OUT-0002".into();
    denied(&mut ledger, payout::roles(&ctx), payout::call(&ctx));
}

#[test]
fn shared_register_rejects_duplicate_transfer_across_loans_gaps_and_replacement() {
    use sacco_ledger_core::transition::register::{DisbursementEntry, Register};
    let mut ledger = ready_for_payment();
    let mut ctx = payout::request();
    let second = descriptor(13);
    // Seed another approved loan of the same principal for this member.
    ledger.put(second.id(), &ledger.loan(loan_id()));
    let mut member = ledger.member(member_id());
    member.loan_ids.push(second.id());
    ledger.put(member_id(), &member);
    ledger.execute(&payout::roles(&ctx), payout::call(&ctx));
    let first: DisbursementEntry = ledger.decode(ctx.accounts[2].id()).expect("first");
    let mut deposit = support::context(7);
    deposit.enroll = false;
    ledger.execute(&support::roles(&deposit), support::instruction(&deposit));
    ctx.enroll = false;
    ctx.accounts[1] = second;
    ctx.accounts[2] = descriptor(14);
    ctx.history.push(first);
    ctx.transfer.request_id = [14; 32];
    ctx.expected = 2;
    denied(&mut ledger, payout::roles(&ctx), payout::call(&ctx));
    ctx.transfer.reference = "OUT-0002".into();
    for case in 0..9 {
        let mut bad = ctx.clone();
        match case {
            0 => bad.history.clear(),
            1 => bad.history[0].transfer.principal += 1,
            2 => bad.expected = 3,
            3 => bad.expected = 1,
            4 => bad.transfer.request_id = [11; 32],
            5 => bad.accounts[3] = descriptor(15),
            6 => bad.enroll = true,
            7 => bad.accounts[2] = descriptor(11),
            _ => bad.history.push(bad.history[0].clone()),
        }
        denied(&mut ledger, payout::roles(&bad), payout::call(&bad));
    }
    let mut roles = payout::roles(&ctx);
    roles[3] = meta(aid(250));
    ledger.execute(&roles, payout::call(&ctx));
    let next: DisbursementEntry = ledger.decode(ctx.accounts[2].id()).expect("second");
    assert_eq!(next.category_number, 2);
    assert_eq!(next.recorder, aid(250));
    ctx.history.push(next);
    let book: Register = ledger.decode(ctx.accounts[3].id()).expect("register");
    assert!(book.matches_disbursements(&ctx.history));
    ctx.history.reverse();
    assert!(!book.matches_disbursements(&ctx.history));
    assert_eq!(ledger.sacco(aid(1)).total_loans_disbursed, 0);
}

#[test]
fn principal_mismatch_error_omits_both_private_amounts() {
    let mut ledger = ready_for_payment();
    let mut ctx = payout::request();
    ctx.transfer.principal = 199_999;
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ledger.execute(&payout::roles(&ctx), payout::call(&ctx))
    }));
    let error = failed.expect_err("principal mismatch");
    let message = error
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| error.downcast_ref::<&str>().copied());
    assert_eq!(message, Some("Principal does not match the loan"));
}

#[test]
fn repayment_checks_authority_linked_member_and_private_roles_before_recording() {
    use sacco_ledger_core::codec::{decode, encode};
    let mut ledger = disbursed();
    let ctx = repayment::request(13, 50_000);
    let pay = repayment::call(&ctx);
    let roles = repayment::roles(&ctx);
    for slot in 0..7 {
        let mut a = roles.clone();
        a[slot].program_account_id = aid(88);
        denied(&mut ledger, a, pay.clone());
        let mut a = roles.clone();
        a.remove(slot);
        denied(&mut ledger, a, pay.clone());
        if (1..=5).contains(&slot) {
            let mut a = roles.clone();
            a[slot].is_authorized = false;
            denied(&mut ledger, a, pay.clone());
        }
        let mut a = roles.clone();
        a[slot].account_id = aid(99);
        denied(&mut ledger, a, pay.clone());
    }
    let mut wrong = ctx.clone();
    wrong.accounts[2] = wrong.accounts[3].clone();
    denied(
        &mut ledger,
        repayment::roles(&wrong),
        repayment::call(&wrong),
    );
    let mut other = ctx.clone();
    other.accounts[3] = descriptor(30);
    let register = ledger
        .decode::<sacco_ledger_core::transition::register::Register>(descriptor(9).id())
        .expect("register");
    ledger.put(other.accounts[3].id(), &register);
    denied(
        &mut ledger,
        repayment::roles(&other),
        repayment::call(&other),
    );
    let input = nssa_core::program::PlanInput {
        self_account_id: support::PROGRAM,
        caller_account_id: Some(aid(91)),
        accounts: roles.clone(),
        instruction_data: encode(&pay),
    };
    assert!(std::panic::catch_unwind(|| sacco_ledger_program::plan(&input, pay.clone())).is_err());
    assert!(decode::<Instruction>(&encode(&(12u8, loan_id(), 1u128, "ref".to_owned()))).is_err());
    denied(
        &mut ledger,
        roles.clone(),
        Instruction::RecordRepayment { private_v1: vec![] },
    );
    let original = ledger.sacco(aid(1));
    for case in 0..3 {
        let mut changed = original.clone();
        match case {
            0 => changed.is_active = false,
            1 => changed.is_verified = false,
            _ => changed.approvers.retain(|id| *id != aid(2)),
        }
        ledger.put(aid(1), &changed);
        denied(&mut ledger, roles.clone(), pay.clone());
    }
    ledger.put(aid(1), &original);
    let mut member = ledger.member(member_id());
    member.loan_ids.clear();
    ledger.put(member_id(), &member);
    denied(&mut ledger, roles, pay);
}

#[test]
fn failed_repayments_leave_no_credit_receipt_or_sequence_gap() {
    use sacco_ledger_core::transition::register::{Register, RepaymentEntry};
    let mut ledger = disbursed();
    let first = repayment::request(13, 50_000);
    for case in 0..9 {
        let mut bad = first.clone();
        match case {
            0 => bad.amount = 0,
            1 => bad.amount = u128::MAX,
            2 => bad.reference = "  ".into(),
            3 => bad.reference = "r".repeat(360),
            4 => bad.request_id = [0; 32],
            5 => bad.provider = "mtn".into(),
            6 => bad.destination.clear(),
            7 => bad.expected = 2,
            _ => bad.accounts[2] = descriptor(11),
        }
        denied(&mut ledger, repayment::roles(&bad), repayment::call(&bad));
    }
    ledger.execute(&repayment::roles(&first), repayment::call(&first));
    denied(
        &mut ledger,
        repayment::roles(&first),
        repayment::call(&first),
    );
    let entry: RepaymentEntry = ledger.decode(first.accounts[2].id()).expect("first");
    assert_eq!(entry.category_number, 1);
    let mut next = repayment::request(14, 50_000);
    next.expected = 2;
    next.history.push(entry);
    for case in 0..8 {
        let mut bad = next.clone();
        match case {
            0 => bad.expected = 1,
            1 => bad.expected = 3,
            2 => bad.history.clear(),
            3 => bad.history[0].amount += 1,
            4 => bad.history.push(bad.history[0].clone()),
            5 => bad.request_id = first.request_id,
            6 => bad.reference = first.reference.clone(),
            _ => bad.amount = 150_001,
        }
        denied(&mut ledger, repayment::roles(&bad), repayment::call(&bad));
    }
    let mut a = repayment::roles(&next);
    a[3] = meta(aid(3));
    ledger.execute(&a, repayment::call(&next));
    assert_eq!(ledger.loan(loan_id()).repaid_amount, 100_000);
    let second: RepaymentEntry = ledger.decode(next.accounts[2].id()).expect("second");
    assert_eq!(second.recorder, aid(3));
    let mut last = repayment::request(15, 100_000);
    last.expected = 3;
    last.history = next.history;
    last.history.push(second);
    last.history.reverse();
    denied(&mut ledger, repayment::roles(&last), repayment::call(&last));
    last.history.reverse();
    ledger.execute(&repayment::roles(&last), repayment::call(&last));
    last.history
        .push(ledger.decode(last.accounts[2].id()).expect("last"));
    let book: Register = ledger.decode(last.accounts[3].id()).expect("register");
    assert!(book.matches_repayments(&last.history));
    assert_eq!(ledger.loan(loan_id()).status, LoanStatus::Repaid);
    assert_eq!(ledger.loan(loan_id()).repaid_amount, 200_000);
    assert_eq!(ledger.sacco(aid(1)).total_loans_repaid, 0);
}

#[test]
fn same_incoming_transfer_cannot_pay_two_loans() {
    let mut ledger = disbursed();
    let first = repayment::request(13, 50_000);
    ledger.execute(&repayment::roles(&first), repayment::call(&first));
    let mut next = repayment::request(14, 50_000);
    next.accounts[1] = descriptor(30);
    let second = next.accounts[1].id();
    let mut loan = ledger.loan(loan_id());
    loan.repaid_amount = 0;
    ledger.put(second, &loan);
    let mut member = ledger.member(member_id());
    member.loan_ids.push(second);
    ledger.put(member_id(), &member);
    next.expected = 2;
    next.history
        .push(ledger.decode(first.accounts[2].id()).expect("first"));
    next.reference = first.reference;
    denied(&mut ledger, repayment::roles(&next), repayment::call(&next));
    next.reference = "NEW-REF".into();
    ledger.execute(&repayment::roles(&next), repayment::call(&next));
    assert_eq!(ledger.loan(second).repaid_amount, 50_000);
}

#[test]
fn deposit_and_repayment_cannot_claim_the_same_incoming_money_in_either_order() {
    use sacco_ledger_core::{
        codec::encode,
        transition::register::{DepositWithRepayments, RepaymentEntry},
    };
    let mut ledger = disbursed();
    let mut deposit = support::context(7);
    deposit.enroll = false;
    ledger.execute(&support::roles(&deposit), support::instruction(&deposit));
    let mut pay = repayment::request(13, 50_000);
    denied(&mut ledger, repayment::roles(&pay), repayment::call(&pay));
    pay.deposits
        .push(ledger.decode(descriptor(7).id()).expect("deposit"));
    let mut bad = pay.clone();
    bad.reference = "MPZA-1001".into();
    denied(&mut ledger, repayment::roles(&bad), repayment::call(&bad));
    bad.deposits[0].request.payment.reference = "FAKE".into();
    denied(&mut ledger, repayment::roles(&bad), repayment::call(&bad));
    ledger.execute(&repayment::roles(&pay), repayment::call(&pay));
    let entry: RepaymentEntry = ledger.decode(descriptor(13).id()).expect("payment");
    let mut next = support::context(8);
    next.enroll = false;
    next.expected = 2;
    next.history = pay.deposits.clone();
    let roles = support::roles(&next);
    let deposit_call =
        |reference: &str, history: Option<RepaymentEntry>| Instruction::RecordDeposit {
            member: member_id(),
            amount: 100_000,
            deposit_type: sacco_ledger_core::DepositType::Savings,
            reference: reference.into(),
            private_v1: match history {
                None => encode(&next),
                Some(r) => encode(&DepositWithRepayments {
                    deposit: next.clone(),
                    repayments: vec![r],
                }),
            },
        };
    denied(&mut ledger, roles.to_vec(), deposit_call("UNIQUE", None));
    denied(
        &mut ledger,
        roles.to_vec(),
        deposit_call(&pay.reference, Some(entry.clone())),
    );
    let mut forged = entry.clone();
    forged.amount += 1;
    denied(
        &mut ledger,
        roles.to_vec(),
        deposit_call("UNIQUE", Some(forged)),
    );
    ledger.execute(&roles, deposit_call("UNIQUE", Some(entry)));
    assert_eq!(ledger.member(member_id()).savings_balance, 200_000);
    assert_eq!(ledger.loan(loan_id()).repaid_amount, 50_000);
}

#[test]
fn previous_disbursement_register_keeps_its_history_across_first_repayment() {
    use sacco_ledger_core::transition::register::{DisbursementEntry, Register};
    let mut ledger = disbursed();
    let ctx = repayment::request(13, 50_000);
    let register = ctx.accounts[3].id();
    let legacy: [u8; 120] = ledger.raw(register)[..120]
        .try_into()
        .expect("legacy layout");
    ledger.put(register, &legacy);
    ledger.execute(&repayment::roles(&ctx), repayment::call(&ctx));
    let book: Register = ledger.decode(register).expect("extended register");
    let paid: DisbursementEntry = ledger.decode(descriptor(11).id()).expect("disbursement");
    assert!(book.matches_disbursements(&[paid]));
    assert!(book.matches_repayments(&[ledger.decode(ctx.accounts[2].id()).expect("first")]));
}

#[test]
fn public_officer_cannot_hide_or_replace_their_link_or_vote_on_own_private_loan() {
    let officer = aid(2);
    let mut ledger = registered_with(Some(officer));
    let mut ctx = request();
    assert_ne!(ctx.applicant.id(), officer);
    assert_ne!(ctx.member.id(), officer);
    for forged in [None, Some(aid(3))] {
        ctx.officer = forged;
        denied(&mut ledger, roles(&ctx), call(&ctx));
    }
    ctx.officer = Some(officer);
    ledger.execute(&roles(&ctx), call(&ctx));
    let loan = ledger.loan(loan_id());
    assert_eq!(loan.officer, Some(officer));
    for vote in [
        approval::review(&loan, officer),
        approval::rejection(&loan, officer),
    ] {
        denied(&mut ledger, approval::roles(aid(1), officer), vote);
    }
    approve(&mut ledger, aid(1), aid(250));
    assert_eq!(ledger.loan(loan_id()).approvals, vec![aid(250)]);
}

#[test]
fn an_officer_link_is_part_of_the_private_loan_budget() {
    let mut ledger = registered_with(Some(aid(2)));
    let mut ctx = request();
    ctx.officer = Some(aid(2));
    ctx.purpose = "a".repeat(70);
    denied(&mut ledger, roles(&ctx), call(&ctx));
    ctx.purpose.pop();
    ledger.execute(&roles(&ctx), call(&ctx));
}

#[test]
fn missing_officer_declaration_is_not_an_unlinked_member() {
    use sacco_ledger_core::codec::{decode, encode};
    let ctx = support::enrollment::enrollment(6, 16, vec![], true);
    let old = encode(&(
        ctx.member,
        ctx.roster,
        ctx.identity,
        ctx.initialize,
        ctx.previous,
    ));
    assert!(decode::<sacco_ledger_core::transition::roster::EnrollmentV1>(&old).is_err());
    let ledger = registered();
    let mut record = ledger.raw(member_id());
    assert_eq!(record.pop(), Some(0));
    assert!(decode::<sacco_ledger_core::Member>(&record).is_err());
}
