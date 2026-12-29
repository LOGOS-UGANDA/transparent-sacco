//! Requires the compiled guest and a compatible development prover.
//! Only synthetic witnesses are used. These proofs cannot certify live settlement.
#[path = "../../tests/support/application.rs"]
mod application;
#[path = "../../tests/support/approval.rs"]
mod approval;
#[path = "private_deposit/auditor.rs"]
mod auditor;
#[path = "../../tests/support/deposit.rs"]
mod deposit;
#[path = "../../tests/support/disbursement.rs"]
mod disbursement;
#[path = "../../tests/support/enrollment.rs"]
mod enrollment;
#[path = "../../tests/support/repayment.rs"]
mod repayment;
use nssa_core::{account::Account, execution_state::RootCall, NullifierWitness, PrivateWitness};
use sacco_ledger_core::transition::roster::{self, Roster};

use deposit::{aid, fixture, PROGRAM};
use lee::{
    execute_and_prove, privacy_preserving_transaction::circuit::ProgramWithDependencies,
    program::Program, ProvingInput,
};
use nssa_core::{EncryptionScheme, SharedSecretKey};
use sacco_ledger_core::{
    codec::decode,
    effect::{Effect, SaccoEffect},
    transition::register::{Entry, Register},
    Member,
};

#[test]
#[ignore = "run explicitly with RISC0_DEV_MODE=1 and SACCO_GUEST_ELF"]
fn mixed_deposit_guest_round_trip() {
    assert_eq!(std::env::var("RISC0_DEV_MODE").as_deref(), Ok("1"));
    let elf =
        std::fs::read(std::env::var_os("SACCO_GUEST_ELF").expect("guest path")).expect("guest ELF");
    let program = Program::new(elf.into()).expect("program");

    let registration = enrollment::registration_fixture();
    let binding = roster::commitment(aid(1), registration.0.shard_selectors[3].account_id);
    let public_enrollment = [aid(1), aid(2), registration.0.shard_selectors[4].account_id];
    let (effects, [account, list]) =
        execute(program.clone(), registration, [6, 12], &public_enrollment);
    assert!(matches!(effects.as_slice(), [
        Effect::Sacco(SaccoEffect::AddMember{admin,legacy:Some(seed)}),
        Effect::RosterAnchor{binding:actual,initialize:true}
    ] if *admin==aid(2) && *seed==roster::history(&[]) && *actual==binding));
    let member = decode::<Member>(account.data.shard(PROGRAM)).expect("new member");
    assert_eq!(member.identity, deposit::descriptor(16).id());
    assert_eq!(member.sacco_id, aid(1));
    assert_eq!(
        (member.savings_balance, member.share_capital_balance),
        (0, 0)
    );
    assert!(member.loan_ids.is_empty());
    let roster = decode::<Roster>(list.data.shard(PROGRAM)).expect("new roster");
    assert_eq!(
        roster,
        Roster {
            sacco: aid(1),
            count: 1,
            history: roster::history(&[deposit::descriptor(16).id()])
        }
    );

    // Feed the actual decrypted enrollment output to the next guest execution.
    // The development witness still uses a synthetic membership proof.
    let (root, mut witnesses) = fixture();
    let NullifierWitness::Update { account: prior, .. } = &mut witnesses[0].nullifier else {
        panic!("expected update")
    };
    *prior = account;
    let public_payment = [aid(1), aid(2), root.shard_selectors[5].account_id];
    let (effects, [credited, receipt, register], notes) = execute_notes(
        program.clone(),
        (root, witnesses),
        [6, 7, 9],
        &public_payment,
    );
    assert!(
        matches!(effects.as_slice(),[Effect::Sacco(SaccoEffect::RecordDeposit{recorder,enroll:true}),Effect::DepositAnchor{enroll:true,..}] if *recorder==aid(2))
    );
    assert_eq!(
        decode::<Member>(credited.data.shard(PROGRAM))
            .expect("member")
            .savings_balance,
        100_000
    );
    let entry = decode::<Entry>(receipt.data.shard(PROGRAM)).expect("receipt");
    assert_eq!(entry.request.payment.reference, "MPZA-1001");
    assert_eq!(entry.category_number, 1);
    let book = decode::<Register>(register.data.shard(PROGRAM)).expect("register");
    assert!(matches!(
        book.check(std::slice::from_ref(&entry), entry.request.clone(), 1),
        Ok(sacco_ledger_core::transition::register::Decision::Replay {
            category_number: 1,
            ..
        })
    ));

    auditor::deposit_checks(&notes, &credited, &receipt);
    let before = credited.data.shard(PROGRAM).clone();
    let confirmation = deposit::confirmation_fixture(receipt, credited);
    assert!(confirmation.0.authorized_accounts.is_empty());
    let (effects, [post, member, identity]) =
        execute(program.clone(), confirmation, [7, 6, 16], &[]);
    assert!(effects.is_empty());
    assert_eq!(member.data.shard(PROGRAM), &before);
    let confirmed = decode::<Entry>(post.data.shard(PROGRAM)).expect("confirmed receipt");
    assert!(confirmed.request.payment.confirmed_by_member);
    assert_eq!(confirmed.acceptance(), entry);

    let ctx = application::request();
    let loan_call = application::fixture(member, identity);
    assert!(loan_call.0.authorized_accounts.is_empty());
    let (effects, [borrower, application_account, _]) =
        execute(program.clone(), loan_call, [6, 10, 16], &[aid(1)]);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Sacco(SaccoEffect::AuthorizeProposal {
            required_approvals: 2
        })]
    ));
    let mut expected = decode::<Member>(&before).expect("original member");
    expected.loan_ids.push(ctx.loan.id());
    assert_eq!(
        decode::<Member>(borrower.data.shard(PROGRAM)).expect("borrower"),
        expected
    );
    let loan =
        decode::<sacco_ledger_core::Loan>(application_account.data.shard(PROGRAM)).expect("loan");
    assert_eq!(loan.sacco_id, aid(1));
    assert_eq!(loan.applicant, ctx.applicant.id());
    assert_eq!(loan.member_id, ctx.member.id());
    assert_eq!(loan.principal, ctx.amount);
    assert_eq!(loan.purpose, ctx.purpose);
    assert_eq!(loan.required_approvals, 2);
    assert_eq!(loan.status, sacco_ledger_core::LoanStatus::Applied);
    let approved = approve_in_sequence(&program, application_account, loan);
    check_disbursement(program, borrower, approved, register, entry, public_payment);
}

fn approve_in_sequence(
    program: &Program,
    mut account: Account,
    mut expected: sacco_ledger_core::Loan,
) -> Account {
    for voter in [2, 3] {
        let vote = approval::fixture(account, voter, approval::review);
        assert_eq!(vote.0.authorized_accounts, vec![aid(voter)]);
        let (effects, [post]) = execute(program.clone(), vote, [10], &[aid(1), aid(voter)]);
        assert!(matches!(effects.as_slice(),
            [Effect::Sacco(SaccoEffect::AuthorizeLoanVote{approver})] if *approver==aid(voter)));
        expected.approvals.push(aid(voter));
        if voter == 3 {
            expected.status = sacco_ledger_core::LoanStatus::Approved;
        }
        let loan = decode::<sacco_ledger_core::Loan>(post.data.shard(PROGRAM)).expect("voted loan");
        assert_eq!(loan, expected);
        if voter == 2 {
            // Alternative synthetic continuation from the pending record, never submitted.
            let rejection = approval::fixture(post.clone(), 3, approval::rejection);
            let (actions, [rejected]) =
                execute(program.clone(), rejection, [10], &[aid(1), aid(3)]);
            assert!(matches!(actions.as_slice(),
                [Effect::Sacco(SaccoEffect::AuthorizeLoanVote{approver})] if *approver==aid(3)));
            let mut alternative = expected.clone();
            alternative.rejectors.push(aid(3));
            alternative.status = sacco_ledger_core::LoanStatus::Rejected;
            assert_eq!(
                decode::<sacco_ledger_core::Loan>(rejected.data.shard(PROGRAM))
                    .expect("rejected loan"),
                alternative
            );
        }
        account = post;
    }
    account
}

fn check_disbursement(
    program: Program,
    member: Account,
    loan: Account,
    register: Account,
    deposit: Entry,
    public: [nssa_core::account::AccountId; 3],
) {
    use sacco_ledger_core::{
        transition::register::{commitment, Decision, DisbursementEntry},
        Loan, LoanStatus,
    };
    let before = member.data.shard(PROGRAM).clone();
    let mut expected = decode::<Loan>(loan.data.shard(PROGRAM)).expect("approved");
    let ctx = disbursement::request();
    let call = disbursement::fixture(member, loan, register);
    let (effects, [member, post, receipt, register], mut notes) =
        execute_notes(program.clone(), call, [6, 10, 11, 9], &public);
    auditor::payout(&notes, &receipt);
    assert!(
        matches!(effects.as_slice(),[Effect::Sacco(SaccoEffect::DisburseLoan{approver,enroll:false}),Effect::DepositAnchor{binding,enroll:false}]
        if *approver==aid(2) && *binding==commitment(aid(1),ctx.accounts[3].id()))
    );
    assert_eq!(member.data.shard(PROGRAM), &before);
    expected.status = LoanStatus::Disbursed;
    expected.evidence_cid = Some(ctx.evidence_cid);
    assert_eq!(
        decode::<Loan>(post.data.shard(PROGRAM)).expect("disbursed"),
        expected
    );
    let entry = decode::<DisbursementEntry>(receipt.data.shard(PROGRAM)).expect("private payout");
    assert_eq!(entry.transfer, ctx.transfer);
    assert_eq!(entry.loan, ctx.accounts[1].id());
    let book = decode::<Register>(register.data.shard(PROGRAM)).expect("shared register");
    assert!(book.matches_disbursements(std::slice::from_ref(&entry)));
    assert!(matches!(
        book.check(std::slice::from_ref(&deposit), deposit.request.clone(), 1),
        Ok(Decision::Replay { .. })
    ));

    // Feed each decrypted result into the next private repayment.
    let mut state = [member, post, register];
    let mut history = vec![];
    for (tag, amount) in [(13, 50_000), (14, 150_000)] {
        let mut ctx = repayment::request(tag, amount);
        ctx.deposits = vec![deposit.clone()];
        ctx.history = history.clone();
        ctx.expected = history.len() as u64 + 1;
        let [member, prior_loan, register] = state;
        let call = repayment::fixture(&ctx, member, prior_loan.clone(), register);
        let (effects, [member, loan, receipt, register], updates) =
            execute_notes(program.clone(), call, [6, 10, tag, 9], &public);
        auditor::loan_checks(&notes, &updates, &loan, &receipt, tag, amount, &prior_loan);
        notes.extend(updates);
        assert!(
            matches!(effects.as_slice(),[Effect::Sacco(SaccoEffect::RecordRepayment{approver}),Effect::DepositAnchor{binding,enroll:false}]
            if *approver==aid(2) && *binding==commitment(aid(1),ctx.accounts[3].id()))
        );
        assert_eq!(member.data.shard(PROGRAM), &before);
        expected.repaid_amount += amount;
        if expected.repaid_amount == expected.principal {
            expected.status = LoanStatus::Repaid;
        }
        assert_eq!(
            decode::<Loan>(loan.data.shard(PROGRAM)).expect("repaid loan"),
            expected
        );
        let repaid = decode::<sacco_ledger_core::transition::register::RepaymentEntry>(
            receipt.data.shard(PROGRAM),
        )
        .expect("repayment receipt");
        assert_eq!(repaid.amount, amount);
        assert_eq!(repaid.reference, ctx.reference);
        assert_eq!(repaid.category_number, ctx.expected);
        assert_eq!(repaid.loan, ctx.accounts[1].id());
        history.push(repaid);
        let book = decode::<Register>(register.data.shard(PROGRAM)).expect("register");
        assert!(book.matches_repayments(&history));
        assert!(book.matches_disbursements(std::slice::from_ref(&entry)));
        assert!(matches!(
            book.check(std::slice::from_ref(&deposit), deposit.request.clone(), 1),
            Ok(Decision::Replay { .. })
        ));
        state = [member, loan, register];
    }
    assert_eq!(expected.status, LoanStatus::Repaid);
}

fn execute<const N: usize>(
    program: Program,
    call: (RootCall, Vec<PrivateWitness>),
    tags: [u8; N],
    expected_public: &[nssa_core::account::AccountId],
) -> (Vec<Effect>, [Account; N]) {
    let (effects, accounts, _) = execute_notes(program, call, tags, expected_public);
    (effects, accounts)
}

fn execute_notes<const N: usize>(
    program: Program,
    (root, witnesses): (RootCall, Vec<PrivateWitness>),
    tags: [u8; N],
    expected_public: &[nssa_core::account::AccountId],
) -> (Vec<Effect>, [Account; N], Vec<nssa_core::PrivateAction>) {
    let (output, proof) = execute_and_prove(
        ProvingInput {
            shard_selectors: root.shard_selectors,
            signers: root.authorized_accounts.into_iter().collect(),
            private_witnesses: witnesses,
            instruction_data: root.instruction_data,
            ciphertext_padding: Some(512),
            ..Default::default()
        },
        &ProgramWithDependencies::new(program, PROGRAM, Default::default()),
    )
    .expect("guest execution");
    assert!(!proof.into_inner().is_empty());
    assert_eq!(
        output
            .public_actions
            .iter()
            .map(|a| a.account_id)
            .collect::<Vec<_>>(),
        expected_public
    );
    let effects: Vec<Effect> = output
        .public_actions
        .iter()
        .flat_map(|a| &a.effects)
        .map(|e| decode(&e.data).expect("public effect"))
        .collect();
    assert_eq!(output.private_actions.len(), N);
    // These synthetic keys have distinct tags within each transaction.
    // A view tag is a lookup hint only. Check the decrypted contents above.
    let read = |tag: u8| {
        let keys = deposit::descriptor(tag);
        let view_tag =
            nssa_core::EncryptedAccountData::compute_view_tag(&keys.nullifier, &keys.viewing);
        let mut matches = output
            .private_actions
            .iter()
            .filter(|action| action.encrypted_post_state.view_tag == view_tag);
        let action = matches.next().expect("missing fixture note");
        assert!(matches.next().is_none(), "fixture view tag collision");
        let note = &action.encrypted_post_state;
        let key =
            SharedSecretKey::decapsulate(&note.epk, &[tag; 32], &[1; 32]).expect("fixture key");
        EncryptionScheme::decrypt(&note.ciphertext, &key, &action.nullifier)
            .expect("fixture account")
            .1
    };
    (effects, tags.map(read), output.private_actions)
}
