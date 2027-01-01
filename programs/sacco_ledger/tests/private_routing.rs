//! Exercise the LEZ account routing engine with synthetic private witnesses.
//! This runs native plan/apply. It does not generate a proof or validate signatures.
#[path = "support/application.rs"]
mod application;
#[path = "support/approval.rs"]
mod approval;
#[path = "support/deposit.rs"]
mod deposit;
#[path = "support/disbursement.rs"]
mod disbursement;
#[path = "support/enrollment.rs"]
mod enrollment;
#[path = "support/repayment.rs"]
mod repayment;
use deposit::{aid, fixture, PROGRAM};
use nssa_core::{
    execution_state::{Backend, DeferPublicEffects, ExecutionError, ExecutionState},
    program::{ApplyInput, ApplyOutput, PlanInput, PlanOutput, ProgramEvent},
};
use sacco_ledger_core::{
    codec::decode,
    effect::{Effect, SaccoEffect},
    transition::register::{Entry, Register},
    Member,
};
struct Native;
impl Backend for Native {
    type Call = ();
    type PublicEffects = DeferPublicEffects;
    type Error = ExecutionError;
    fn plan(
        &mut self,
        input: &PlanInput,
        _: &ExecutionState<'_>,
    ) -> Result<(PlanOutput, ()), ExecutionError> {
        let call = decode(&input.instruction_data).expect("instruction");
        Ok((sacco_ledger_program::plan(input, call).output().clone(), ()))
    }
    fn apply(&mut self, _: &mut (), input: &ApplyInput) -> Result<ApplyOutput, ExecutionError> {
        let effect = decode(&input.effect_data).expect("effect");
        let post = sacco_ledger_program::apply(effect, &input.pre_data);
        Ok(ApplyOutput::new(
            input.clone(),
            post.map(|b| b.try_into().expect("shard")),
        ))
    }
    fn complete(
        &mut self,
        _: (),
        _: Vec<ProgramEvent>,
        _: &ExecutionState<'_>,
    ) -> Result<(), ExecutionError> {
        Ok(())
    }
}

#[test]
fn engine_keeps_credit_receipt_and_register_private() {
    let (root, witnesses) = fixture();
    let ids: Vec<_> = root.shard_selectors.iter().map(|s| s.account_id).collect();
    let out = ExecutionState::initialize(root, &witnesses)
        .expect("init")
        .run(&mut Native)
        .expect("execute");
    assert_eq!(out.private_accounts.len(), 3);
    let shard = |slot: usize| out.private_accounts[&ids[slot]].shard(PROGRAM);
    assert_eq!(
        decode::<Member>(shard(1)).expect("member").savings_balance,
        100_000
    );
    let entry = decode::<Entry>(shard(2)).expect("receipt");
    assert_eq!(entry.request.payment.reference, "MPZA-1001");
    assert_eq!(entry.category_number, 1);
    let _book = decode::<Register>(shard(4)).expect("register");
    assert_eq!(
        out.public.iter().map(|a| a.account_id).collect::<Vec<_>>(),
        vec![ids[0], ids[3], ids[5]]
    );
    let effects: Vec<Effect> = out
        .public
        .iter()
        .flat_map(|a| &a.effects)
        .map(|e| decode(&e.data).expect("public effect"))
        .collect();
    assert!(
        matches!(effects.as_slice(),[Effect::Sacco(SaccoEffect::RecordDeposit{recorder,enroll:true}),Effect::DepositAnchor{enroll:true,..}] if *recorder==aid(2))
    );
}

#[test]
fn missing_private_witness_while_only_recorder_signs_fails_before_effects() {
    for missing in 0..3 {
        let (root, mut witnesses) = fixture();
        witnesses.remove(missing);
        let state = ExecutionState::initialize(root, &witnesses).expect("init");
        let failure =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.run(&mut Native)));
        assert!(failure.is_err_and(|p| p
            .downcast_ref::<String>()
            .is_some_and(|s| s.contains("Missing private authorization"))
            || p.downcast_ref::<&str>()
                .is_some_and(|s| s.contains("Missing private authorization"))));
    }
}

#[test]
fn enrollment_requires_both_private_witnesses_even_with_admin() {
    for (missing, expected) in [
        "Missing private member authorization",
        "Missing private roster authorization",
    ]
    .into_iter()
    .enumerate()
    {
        let (root, mut witnesses) = enrollment::registration_fixture();
        witnesses.remove(missing);
        let state = ExecutionState::initialize(root, &witnesses).expect("init");
        let failure =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.run(&mut Native)));
        assert!(failure.is_err_and(
            |p| p.downcast_ref::<String>().is_some_and(|s| *s == expected)
                || p.downcast_ref::<&str>().is_some_and(|s| *s == expected)
        ));
    }
}

#[test]
fn confirmation_has_no_public_roles_and_requires_every_private_witness() {
    use nssa_core::account::Account;
    let (root, witnesses) = fixture();
    let recorded = ExecutionState::initialize(root, &witnesses)
        .expect("init")
        .run(&mut Native)
        .expect("record");
    let account = |tag| {
        Account::default().with_shard(
            PROGRAM,
            recorded.private_accounts[&deposit::descriptor(tag).id()]
                .shard(PROGRAM)
                .clone(),
        )
    };
    for missing in 0..=3 {
        let (root, mut witnesses) = deposit::confirmation_fixture(account(7), account(6));
        assert!(root.authorized_accounts.is_empty());
        if missing == 3 {
            let out = ExecutionState::initialize(root, &witnesses)
                .expect("init")
                .run(&mut Native)
                .expect("confirm");
            assert!(out.public.is_empty());
            let post = out.private_accounts[&deposit::descriptor(7).id()].shard(PROGRAM);
            assert!(
                decode::<Entry>(post)
                    .expect("receipt")
                    .request
                    .payment
                    .confirmed_by_member
            );
        } else {
            witnesses.remove(missing);
            let state = ExecutionState::initialize(root, &witnesses).expect("init");
            let failure =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.run(&mut Native)));
            let expected = "Missing private confirmation authorization";
            assert!(failure.is_err_and(|p| p
                .downcast_ref::<String>()
                .is_some_and(|s| *s == expected)
                || p.downcast_ref::<&str>().is_some_and(|s| *s == expected)));
        }
    }
}

#[test]
fn loan_requires_all_private_witnesses_and_only_exposes_sacco_threshold() {
    use nssa_core::account::Account;
    let (root, witnesses) = enrollment::registration_fixture();
    let enrolled = ExecutionState::initialize(root, &witnesses)
        .expect("init")
        .run(&mut Native)
        .expect("enroll");
    let ctx = application::request();
    for missing in 0..=3 {
        let member = Account::default().with_shard(
            PROGRAM,
            enrolled.private_accounts[&ctx.member.id()]
                .shard(PROGRAM)
                .clone(),
        );
        let (root, mut witnesses) = application::fixture(member, Account::default());
        if missing < 3 {
            witnesses.remove(missing);
            let state = ExecutionState::initialize(root, &witnesses).expect("init");
            let failed =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.run(&mut Native)));
            let expected = "Missing private loan authorization";
            assert!(failed.is_err_and(|p| p
                .downcast_ref::<String>()
                .is_some_and(|s| *s == expected)
                || p.downcast_ref::<&str>().is_some_and(|s| *s == expected)));
            continue;
        }
        let out = ExecutionState::initialize(root, &witnesses)
            .expect("init")
            .run(&mut Native)
            .expect("apply");
        assert_eq!(out.public.len(), 1);
        let public = &out.public[0];
        assert_eq!(public.account_id, aid(1));
        assert!(!public.is_authorized);
        assert_eq!(public.effects.len(), 1);
        assert!(matches!(
            decode::<Effect>(&public.effects[0].data),
            Ok(Effect::Sacco(SaccoEffect::AuthorizeProposal {
                required_approvals: 2
            }))
        ));
        assert_eq!(out.private_accounts.len(), 3);
        let loan =
            decode::<sacco_ledger_core::Loan>(out.private_accounts[&ctx.loan.id()].shard(PROGRAM))
                .expect("loan");
        assert_eq!(loan.purpose, ctx.purpose);
        assert_eq!(loan.principal, ctx.amount);
    }
}

#[test]
fn committee_vote_requires_private_loan_and_public_signer() {
    use nssa_core::account::Account;
    use sacco_ledger_core::{codec::encode, Loan, LoanStatus};
    let ctx = application::request();
    let loan = Loan {
        sacco_id: aid(1),
        member_id: ctx.member.id(),
        applicant: ctx.applicant.id(),
        officer: None,
        principal: ctx.amount,
        purpose: ctx.purpose,
        status: LoanStatus::Applied,
        approvals: vec![],
        rejectors: vec![],
        evidence_cid: None,
        repaid_amount: 0,
        required_approvals: 2,
    };
    for reject in [false, true] {
        let fixture = || {
            approval::fixture(
                Account::default().with_shard(PROGRAM, encode(&loan).try_into().expect("loan")),
                2,
                if reject {
                    approval::rejection
                } else {
                    approval::review
                },
            )
        };
        for missing_loan in [true, false] {
            let (mut root, mut witnesses) = fixture();
            let expected = if missing_loan {
                witnesses.clear();
                "Missing private loan authorization"
            } else {
                root.authorized_accounts.clear();
                "Approver must authorize"
            };
            let state = ExecutionState::initialize(root, &witnesses).expect("init");
            let failed =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.run(&mut Native)));
            assert!(failed.is_err_and(|p| p
                .downcast_ref::<String>()
                .is_some_and(|s| *s == expected)
                || p.downcast_ref::<&str>().is_some_and(|s| *s == expected)));
        }
        let (root, witnesses) = fixture();
        let out = ExecutionState::initialize(root, &witnesses)
            .expect("init")
            .run(&mut Native)
            .expect("vote");
        assert_eq!(out.public.len(), 2);
        let sacco = &out.public[0];
        assert_eq!(sacco.account_id, aid(1));
        assert!(!sacco.is_authorized);
        assert_eq!(sacco.effects.len(), 1);
        assert!(
            matches!(decode::<Effect>(&sacco.effects[0].data),Ok(Effect::Sacco(SaccoEffect::AuthorizeLoanVote{approver})) if approver==aid(2))
        );
        let voter = &out.public[1];
        assert_eq!(voter.account_id, aid(2));
        assert!(voter.is_authorized && voter.effects.is_empty());
        assert_eq!(out.private_accounts.len(), 1);
        let data = out.private_accounts[&ctx.loan.id()].shard(PROGRAM);
        let mut expected = loan.clone();
        if reject {
            expected.rejectors.push(aid(2));
            expected.status = LoanStatus::Rejected;
        } else {
            expected.approvals.push(aid(2));
        }
        assert_eq!(decode::<Loan>(data).expect("loan"), expected);
    }
}

#[test]
fn missing_disbursement_witness_cannot_be_replaced_by_the_public_signer() {
    use nssa_core::account::Account;
    for missing in 0..4 {
        let (root, mut witnesses) =
            disbursement::fixture(Account::default(), Account::default(), Account::default());
        witnesses.remove(missing);
        let state = ExecutionState::initialize(root, &witnesses).expect("init");
        let failure =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.run(&mut Native)));
        assert!(failure.is_err_and(|p| p
            .downcast_ref::<String>()
            .is_some_and(|s| s.contains("Missing private authorization"))
            || p.downcast_ref::<&str>()
                .is_some_and(|s| s.contains("Missing private authorization"))));
    }
}

#[test]
fn missing_repayment_witness_cannot_be_replaced_by_the_public_signer() {
    use nssa_core::account::Account;
    for missing in 0..4 {
        let (root, mut witnesses) = repayment::fixture(
            &repayment::request(13, 50_000),
            Account::default(),
            Account::default(),
            Account::default(),
        );
        witnesses.remove(missing);
        let state = ExecutionState::initialize(root, &witnesses).expect("init");
        let failure =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| state.run(&mut Native)));
        assert!(failure.is_err_and(|p| p
            .downcast_ref::<String>()
            .is_some_and(|s| s.contains("Missing private authorization"))
            || p.downcast_ref::<&str>()
                .is_some_and(|s| s.contains("Missing private authorization"))));
    }
}
