//! The loan shard: lifecycle, ownership and the repayment cap.

use super::register::{PrivateAccount, MAX_BYTES};
use crate::codec::{decode, encode};
use crate::effect::LoanEffect;
use crate::{Loan, LoanStatus, MAX_APPROVERS};
use borsh::{BorshDeserialize, BorshSerialize};

/// Submitted only inside a private proof request. The member and applicant
/// descriptors may be identical if the registered identity is the member.
#[derive(Clone, BorshSerialize, BorshDeserialize)]
pub struct ApplicationV1 {
    pub member: PrivateAccount,
    pub loan: PrivateAccount,
    pub applicant: PrivateAccount,
    pub amount: u128,
    pub purpose: String,
    pub required_approvals: u8,
    /// Planned UTF-8 length of the later evidence identifier. Admission
    /// checks capacity only. Disbursement must check the actual record.
    pub evidence_bytes: u16,
    /// Must match the private membership record, including absence.
    pub officer: Option<crate::AccountId>,
}

/// The committee must review the current private loan before voting.
/// The digest stays private and covers the loan address, voter and all prior votes.
#[derive(Clone, BorshSerialize, BorshDeserialize)]
pub struct VoteV1 {
    pub loan: PrivateAccount,
    pub expected: [u8; 32],
}

/// Retain the approval request name and serialization for existing callers.
pub type ApprovalV1 = VoteV1;

impl Loan {
    fn is_borrower(&self, account: crate::AccountId) -> bool {
        account == self.applicant || account == self.member_id || self.officer == Some(account)
    }

    #[must_use]
    pub fn rejection_digest(
        &self,
        loan_id: crate::AccountId,
        approver: crate::AccountId,
    ) -> [u8; 32] {
        super::register::digest(&encode(&(b"sacco/loan/reject/v1", loan_id, approver, self)))
    }

    #[must_use]
    pub fn approval_digest(
        &self,
        loan_id: crate::AccountId,
        approver: crate::AccountId,
    ) -> [u8; 32] {
        super::register::digest(&encode(&(
            b"sacco/loan/approve/v1",
            loan_id,
            approver,
            self,
        )))
    }
}

/// Applies a loan effect to the loan shard.
///
/// The SACCO shard authorizes approvers, but it cannot read this account, so
/// every transition re-checks that the effect names the SACCO that owns the
/// loan and the member account it was opened for.
#[must_use]
pub fn apply(effect: LoanEffect, pre: &[u8]) -> Option<Vec<u8>> {
    match effect {
        LoanEffect::Init {
            sacco,
            member,
            applicant,
            officer,
            principal,
            purpose,
            required_approvals,
            evidence_bytes,
        } => {
            assert!(pre.is_empty(), "Loan account must be uninitialized");
            assert!(principal > 0, "Loan amount must be greater than 0");
            assert!(!purpose.trim().is_empty(), "Loan purpose must not be empty");
            let bytes = encode(&Loan {
                sacco_id: sacco,
                member_id: member,
                applicant,
                officer,
                principal,
                purpose,
                status: LoanStatus::Applied,
                approvals: vec![],
                rejectors: vec![],
                evidence_cid: None,
                repaid_amount: 0,
                required_approvals,
            });
            // Applied already includes the Vec lengths and Option discriminant.
            // At most the pinned vote count is needed, including a final rejection.
            assert!(evidence_bytes > 0, "Missing evidence size");
            let votes = usize::from(required_approvals) * encode(&applicant).len();
            let evidence = 4 + usize::from(evidence_bytes);
            assert!(
                bytes.len() + votes + evidence <= MAX_BYTES,
                "Loan exceeds private shard budget"
            );
            Some(bytes)
        }
        LoanEffect::Approve {
            sacco,
            approver,
            loan_id,
            expected,
        } => {
            assert!(pre.len() <= MAX_BYTES, "Loan exceeds private shard budget");
            let mut loan = decode_loan(pre);
            assert_eq!(loan.sacco_id, sacco, "Loan belongs to a different SACCO");
            assert_eq!(
                loan.status,
                LoanStatus::Applied,
                "Loan is not in Applied state"
            );
            assert!(
                !loan.is_borrower(approver),
                "Applicant cannot approve their own loan"
            );
            assert!(
                !loan.approvals.contains(&approver),
                "Already approved by this approver"
            );
            assert!(
                !loan.rejectors.contains(&approver),
                "Already rejected by this approver"
            );
            assert!(
                loan.approvals.len() < MAX_APPROVERS,
                "Approval limit reached"
            );
            let threshold = usize::from(loan.required_approvals);
            assert!(
                threshold <= MAX_APPROVERS && loan.approvals.len() < threshold,
                "Invalid approval threshold"
            );
            assert!(
                loan.approval_digest(loan_id, approver) == expected,
                "Loan changed since review"
            );
            loan.approvals.push(approver);
            if loan.approvals.len() == threshold {
                loan.status = LoanStatus::Approved;
            }
            let bytes = encode(&loan);
            assert!(
                bytes.len() <= MAX_BYTES,
                "Loan exceeds private shard budget"
            );
            Some(bytes)
        }
        LoanEffect::Reject {
            sacco,
            approver,
            loan_id,
            expected,
        } => {
            assert!(pre.len() <= MAX_BYTES, "Loan exceeds private shard budget");
            let mut loan = decode_loan(pre);
            assert_eq!(loan.sacco_id, sacco, "Loan belongs to a different SACCO");
            assert_eq!(
                loan.status,
                LoanStatus::Applied,
                "Loan is not in Applied state"
            );
            assert!(
                !loan.is_borrower(approver),
                "Applicant cannot reject their own loan"
            );
            assert!(loan.rejectors.is_empty(), "Loan already has a rejection");
            assert!(
                !loan.approvals.contains(&approver),
                "Approver already approved this loan"
            );
            let threshold = usize::from(loan.required_approvals);
            assert!(
                threshold <= MAX_APPROVERS && loan.approvals.len() < threshold,
                "Invalid approval threshold"
            );
            assert!(
                loan.rejection_digest(loan_id, approver) == expected,
                "Loan changed since review"
            );
            loan.rejectors.push(approver);
            loan.status = LoanStatus::Rejected;
            let bytes = encode(&loan);
            assert!(
                bytes.len() <= MAX_BYTES,
                "Loan exceeds private shard budget"
            );
            Some(bytes)
        }
        LoanEffect::Disburse {
            sacco,
            member,
            evidence_cid,
            principal,
        } => {
            assert!(pre.len() <= MAX_BYTES, "Loan exceeds private shard budget");
            let mut loan = decode_loan(pre);
            assert!(loan.sacco_id == sacco, "Loan belongs to a different SACCO");
            assert!(
                loan.member_id == member,
                "Member account does not match the loan"
            );
            assert!(
                loan.status == LoanStatus::Approved,
                "Loan must be approved before disbursement"
            );
            assert!(
                !evidence_cid.trim().is_empty(),
                "Disbursement evidence must not be empty"
            );
            assert!(
                principal == loan.principal,
                "Principal does not match the loan"
            );
            assert!(
                principal > 0
                    && loan.repaid_amount == 0
                    && loan.evidence_cid.is_none()
                    && loan.rejectors.is_empty(),
                "Invalid approved loan"
            );
            let threshold = usize::from(loan.required_approvals);
            assert!(
                (1..=MAX_APPROVERS).contains(&threshold)
                    && loan.approvals.len() == threshold
                    && loan
                        .approvals
                        .iter()
                        .enumerate()
                        .all(|(i, id)| !loan.is_borrower(*id) && !loan.approvals[..i].contains(id)),
                "Invalid approval record"
            );
            loan.status = LoanStatus::Disbursed;
            loan.evidence_cid = Some(evidence_cid);
            let bytes = encode(&loan);
            assert!(
                bytes.len() <= MAX_BYTES,
                "Loan exceeds private shard budget"
            );
            Some(bytes)
        }
        LoanEffect::Repay {
            sacco,
            member,
            amount,
            reference,
        } => {
            assert!(pre.len() <= MAX_BYTES, "Loan exceeds private shard budget");
            let mut loan = decode_loan(pre);
            assert!(loan.sacco_id == sacco, "Loan belongs to a different SACCO");
            assert!(
                loan.member_id == member,
                "Member account does not match the loan"
            );
            assert!(amount > 0, "Repayment must be greater than 0");
            assert!(
                !reference.trim().is_empty(),
                "Repayment reference must not be empty"
            );
            assert!(
                loan.status == LoanStatus::Disbursed,
                "Loan is not in Disbursed state"
            );
            let outstanding = loan
                .principal
                .checked_sub(loan.repaid_amount)
                .expect("repaid exceeds principal");
            assert!(
                amount <= outstanding,
                "Repayment exceeds outstanding principal"
            );
            loan.repaid_amount = loan
                .repaid_amount
                .checked_add(amount)
                .expect("repaid overflow");
            if loan.repaid_amount == loan.principal {
                loan.status = LoanStatus::Repaid;
            }
            let bytes = encode(&loan);
            assert!(
                bytes.len() <= MAX_BYTES,
                "Loan exceeds private shard budget"
            );
            Some(bytes)
        }
    }
}

fn decode_loan(pre: &[u8]) -> Loan {
    decode(pre).expect("Loan shard must hold valid Loan data")
}

/// A disbursed loan for tests in this module.
#[cfg(test)]
pub fn disbursed(principal: u128) -> Loan {
    use crate::AccountId;

    Loan {
        sacco_id: AccountId::new([1; 32]),
        member_id: AccountId::new([6; 32]),
        applicant: AccountId::new([6; 32]),
        officer: None,
        principal,
        purpose: "school fees".into(),
        status: LoanStatus::Disbursed,
        approvals: vec![AccountId::new([2; 32])],
        rejectors: vec![],
        evidence_cid: Some("cid".into()),
        repaid_amount: 0,
        required_approvals: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AccountId;

    fn sacco() -> AccountId {
        AccountId::new([1; 32])
    }

    fn member() -> AccountId {
        AccountId::new([6; 32])
    }

    #[test]
    fn the_cap_is_the_outstanding_principal() {
        let pre = encode(&disbursed(100));
        assert!(apply(
            LoanEffect::Repay {
                sacco: sacco(),
                member: member(),
                amount: 100,
                reference: "ok".into()
            },
            &pre
        )
        .is_some());
    }

    #[test]
    #[should_panic(expected = "Repayment exceeds outstanding principal")]
    fn overpaying_the_outstanding_principal_is_refused() {
        let pre = encode(&disbursed(100));
        let _ = apply(
            LoanEffect::Repay {
                sacco: sacco(),
                member: member(),
                amount: 101,
                reference: "no".into(),
            },
            &pre,
        );
    }

    #[test]
    #[should_panic(expected = "Loan belongs to a different SACCO")]
    fn a_loan_cannot_be_repaid_through_another_sacco() {
        let pre = encode(&disbursed(100));
        let _ = apply(
            LoanEffect::Repay {
                sacco: AccountId::new([9; 32]),
                member: member(),
                amount: 1,
                reference: "no".into(),
            },
            &pre,
        );
    }

    #[test]
    #[should_panic(expected = "Member account does not match the loan")]
    fn a_loan_cannot_be_repaid_for_another_member() {
        let pre = encode(&disbursed(100));
        let _ = apply(
            LoanEffect::Repay {
                sacco: sacco(),
                member: AccountId::new([7; 32]),
                amount: 1,
                reference: "no".into(),
            },
            &pre,
        );
    }

    #[test]
    fn the_final_repayment_closes_the_loan() {
        let pre = encode(&disbursed(100));
        let post = apply(
            LoanEffect::Repay {
                sacco: sacco(),
                member: member(),
                amount: 100,
                reference: "ok".into(),
            },
            &pre,
        )
        .expect("writes");
        assert_eq!(decode_loan(&post).status, LoanStatus::Repaid);
    }

    #[test]
    #[should_panic(expected = "Approver already approved this loan")]
    fn an_approver_cannot_reject_after_approving() {
        let loan = Loan {
            status: LoanStatus::Applied,
            approvals: vec![AccountId::new([2; 32])],
            ..disbursed(100)
        };
        let _ = apply(
            LoanEffect::Reject {
                sacco: sacco(),
                approver: AccountId::new([2; 32]),
                loan_id: AccountId::new([10; 32]),
                expected: loan.rejection_digest(AccountId::new([10; 32]), AccountId::new([2; 32])),
            },
            &encode(&loan),
        );
    }

    fn approval(loan: &Loan, approver: AccountId) -> LoanEffect {
        let loan_id = AccountId::new([10; 32]);
        LoanEffect::Approve {
            sacco: sacco(),
            approver,
            loan_id,
            expected: loan.approval_digest(loan_id, approver),
        }
    }

    #[test]
    #[should_panic(expected = "Applicant cannot approve their own loan")]
    fn an_applicant_cannot_approve_their_own_loan() {
        let loan = Loan {
            status: LoanStatus::Applied,
            approvals: vec![],
            ..disbursed(100)
        };
        let _ = apply(approval(&loan, member()), &encode(&loan));
    }

    #[test]
    fn reaching_the_threshold_approves_the_loan() {
        let loan = Loan {
            status: LoanStatus::Applied,
            approvals: vec![],
            required_approvals: 2,
            ..disbursed(100)
        };
        let once = apply(approval(&loan, AccountId::new([2; 32])), &encode(&loan)).expect("writes");
        assert_eq!(decode_loan(&once).status, LoanStatus::Applied);
        let twice = apply(
            approval(&decode_loan(&once), AccountId::new([3; 32])),
            &once,
        )
        .expect("writes");
        assert_eq!(decode_loan(&twice).status, LoanStatus::Approved);
    }
}
