//! Exercise the real SACCO authorization rules without a prover or wallet.
use sacco_ledger_core::{
    codec::{decode, encode},
    effect::SaccoEffect,
    transition::sacco::apply,
    AccountId, Sacco,
};

fn committee() -> (Vec<u8>, AccountId) {
    let admin = AccountId::new([2; 32]);
    let supervisor = AccountId::new([3; 32]);
    let mut live = Sacco::register(
        "Fixture".into(),
        "001".into(),
        AccountId::new([4; 32]),
        admin,
    );
    live.is_verified = true;
    let post = apply(
        SaccoEffect::AddSupervisor { admin, supervisor },
        &encode(&live),
    )
    .expect("enroll supervisor");
    let updated: Sacco = decode(&post).expect("committee roster");
    assert!(updated.supervisory_committee.contains(&supervisor));
    assert!(!updated.approvers.contains(&supervisor));
    (post, supervisor)
}

#[test]
#[should_panic(expected = "Not a SACCO approver")]
fn supervisor_cannot_vote_on_a_loan() {
    let (state, approver) = committee();
    let _ = apply(SaccoEffect::AuthorizeLoanVote { approver }, &state);
}

#[test]
#[should_panic(expected = "Not a SACCO approver")]
fn supervisor_cannot_post_a_repayment() {
    let (state, approver) = committee();
    let _ = apply(SaccoEffect::RecordRepayment { approver }, &state);
}

#[test]
#[should_panic(expected = "Only SACCO approvers can record deposits or loan disbursements")]
fn supervisor_cannot_disburse_a_loan() {
    let (state, approver) = committee();
    let _ = apply(
        SaccoEffect::DisburseLoan {
            approver,
            enroll: false,
        },
        &state,
    );
}
