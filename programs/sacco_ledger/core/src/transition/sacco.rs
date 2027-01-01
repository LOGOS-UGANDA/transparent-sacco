//! The SACCO shard: registration, verification and role composition.

use crate::codec::{decode, encode};
use crate::effect::SaccoEffect;
use crate::{
    is_approver, is_valid_period_label, Sacco, MAX_APPROVERS, MAX_PERIOD_SUMMARIES,
    MAX_SACCO_MEMBERS, MAX_SUPERVISORS,
};

// Local pilot only. The prefix cannot be the length of a valid SACCO name
// in a shard. It survives every ordinary write, including role changes.
pub(crate) const GROUPED: &[u8] = b"\xff\xff\xff\xffSG01";

/// Applies a SACCO effect to the SACCO shard.
#[must_use]
pub fn apply(effect: SaccoEffect, pre: &[u8]) -> Option<Vec<u8>> {
    if let Some(inner) = pre.strip_prefix(GROUPED) {
        assert!(!inner.is_empty(), "Missing grouped SACCO");
        assert!(
            !matches!(effect, SaccoEffect::HoldTotals { .. }),
            "Grouped reporting requires a coverage check"
        );
        return apply_plain(effect, inner).map(|next| [GROUPED, next.as_slice()].concat());
    }
    apply_plain(effect, pre)
}

fn apply_plain(effect: SaccoEffect, pre: &[u8]) -> Option<Vec<u8>> {
    match effect {
        SaccoEffect::Register {
            name,
            registration_number,
            treasury,
            admin,
        } => {
            assert!(pre.is_empty(), "Sacco account must be uninitialized");
            assert!(!name.is_empty(), "Sacco name must not be empty");
            assert!(
                !registration_number.is_empty(),
                "Registration number must not be empty"
            );
            Some(encode(&Sacco::register(
                name,
                registration_number,
                treasury,
                admin,
            )))
        }
        SaccoEffect::Verify { admin } => {
            let mut sacco = decode_sacco(pre);
            assert!(sacco.is_active, "Sacco must be active");
            assert_eq!(sacco.admin, admin, "Only the SACCO admin can verify in v1");
            assert!(
                sacco.required_approvals >= 2,
                "Approval threshold must be at least 2 before verification"
            );
            sacco.is_verified = true;
            Some(encode(&sacco))
        }
        SaccoEffect::AddApprover { admin, approver } => {
            let mut sacco = decode_sacco(pre);
            assert_eq!(sacco.admin, admin, "Only the SACCO admin can add approvers");
            assert!(
                sacco.approvers.len() < MAX_APPROVERS,
                "Approver limit reached"
            );
            assert!(
                !sacco.approvers.contains(&approver),
                "Approver already registered"
            );
            assert!(
                !sacco.supervisory_committee.contains(&approver),
                "Supervisory Committee members cannot also be approvers"
            );
            sacco.approvers.push(approver);
            Some(encode(&sacco))
        }
        SaccoEffect::SetRequiredApprovals {
            admin,
            required_approvals,
        } => {
            let mut sacco = decode_sacco(pre);
            assert_eq!(sacco.admin, admin, "Only the SACCO admin can set approvals");
            assert!(
                usize::from(required_approvals) >= 2
                    && usize::from(required_approvals) <= sacco.approvers.len().saturating_sub(1),
                "Threshold must be between 2 and one less than the approver count"
            );
            sacco.required_approvals = required_approvals;
            Some(encode(&sacco))
        }
        SaccoEffect::AddSupervisor { admin, supervisor } => {
            let mut sacco = decode_sacco(pre);
            assert_eq!(
                sacco.admin, admin,
                "Only the SACCO admin can add supervisors"
            );
            assert!(
                sacco.supervisory_committee.len() < MAX_SUPERVISORS,
                "Supervisor limit reached"
            );
            assert!(
                !sacco.supervisory_committee.contains(&supervisor),
                "Supervisor already registered"
            );
            assert!(
                !sacco.approvers.contains(&supervisor),
                "Approvers cannot also sit on the Supervisory Committee"
            );
            sacco.supervisory_committee.push(supervisor);
            Some(encode(&sacco))
        }
        SaccoEffect::AddMember { admin, legacy } => {
            let sacco = decode_sacco(pre);
            assert_eq!(sacco.admin, admin, "Only the SACCO admin can add members");
            assert!(sacco.is_active, "Sacco must be active");
            if let Some(seed) = legacy {
                assert!(
                    sacco.member_ids.len() < MAX_SACCO_MEMBERS,
                    "Member limit reached"
                );
                assert!(
                    seed == super::roster::history(&sacco.member_ids),
                    "Incomplete legacy membership list"
                );
            }
            None
        }
        SaccoEffect::DisburseLoan {
            approver: recorder,
            enroll,
        }
        | SaccoEffect::RecordDeposit { recorder, enroll } => {
            let sacco = decode_sacco(pre);
            assert!(sacco.is_verified, "Sacco is not verified");
            assert!(sacco.is_active, "Sacco must be active");
            assert!(
                is_approver(&sacco, &recorder),
                "Only SACCO approvers can record deposits or loan disbursements"
            );
            if enroll {
                assert_eq!(
                    sacco.admin, recorder,
                    "Only the SACCO admin can enroll the register"
                );
            }
            None
        }
        SaccoEffect::AuthorizeProposal { required_approvals } => {
            let sacco = decode_sacco(pre);
            assert!(sacco.is_active, "Sacco must be active");
            assert!(sacco.is_verified, "Sacco is not verified");
            assert_eq!(
                required_approvals, sacco.required_approvals,
                "Approver threshold does not match the SACCO configuration"
            );
            None
        }
        SaccoEffect::RecordRepayment { approver } | SaccoEffect::AuthorizeLoanVote { approver } => {
            let sacco = decode_sacco(pre);
            assert!(sacco.is_active, "Sacco must be active");
            assert!(sacco.is_verified, "Sacco is not verified");
            assert!(is_approver(&sacco, &approver), "Not a SACCO approver");
            None
        }
        SaccoEffect::AuthorizeApprover { approver } => {
            let sacco = decode_sacco(pre);
            assert!(sacco.is_verified, "Sacco is not verified");
            assert!(is_approver(&sacco, &approver), "Not a SACCO approver");
            None
        }
        SaccoEffect::ProposeExpense {
            proposer,
            amount,
            required_approvals,
        } => {
            let sacco = decode_sacco(pre);
            assert!(sacco.is_verified, "Sacco is not verified");
            assert!(is_approver(&sacco, &proposer), "Not a SACCO approver");
            assert!(amount > 0, "Expense amount must be greater than 0");
            assert_eq!(
                required_approvals, sacco.required_approvals,
                "Approver threshold does not match the SACCO configuration"
            );
            None
        }
        SaccoEffect::ExecuteExpense { approver, amount } => {
            let mut sacco = decode_sacco(pre);
            assert!(sacco.is_verified, "Sacco is not verified");
            assert!(is_approver(&sacco, &approver), "Not a SACCO approver");
            sacco.total_expenses = sacco
                .total_expenses
                .checked_add(amount)
                .expect("expense total overflow");
            Some(encode(&sacco))
        }
        SaccoEffect::HoldTotals {
            label,
            totals,
            poster,
        } => {
            let mut sacco = decode_sacco(pre);
            assert!(sacco.is_verified, "Sacco is not verified");
            assert!(is_approver(&sacco, &poster), "Not a SACCO approver");
            assert!(
                is_valid_period_label(&label),
                "Period label must use YYYY-MM format"
            );
            assert!(
                !sacco.period_labels.contains(&label),
                "Period label was already posted"
            );
            assert!(
                sacco.period_labels.len() < MAX_PERIOD_SUMMARIES,
                "Period summary limit reached"
            );
            assert_eq!(
                totals,
                crate::Totals::of(&sacco),
                "Totals do not match the SACCO's live totals"
            );
            sacco.period_labels.push(label);
            Some(encode(&sacco))
        }
    }
}

fn decode_sacco(pre: &[u8]) -> Sacco {
    decode(pre).expect("Sacco shard must hold valid Sacco data")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AccountId;

    fn registered() -> Sacco {
        Sacco::register(
            "Kampala Traders SACCO".into(),
            "UG-SACCO-001".into(),
            AccountId::new([9; 32]),
            AccountId::new([2; 32]),
        )
    }

    #[test]
    #[should_panic(expected = "Sacco account must be uninitialized")]
    fn register_is_write_once() {
        let pre = encode(&registered());
        let effect = SaccoEffect::Register {
            name: "Other".into(),
            registration_number: "UG-2".into(),
            treasury: AccountId::new([8; 32]),
            admin: AccountId::new([3; 32]),
        };
        let _ = apply(effect, &pre);
    }

    #[test]
    #[should_panic(expected = "Only the SACCO admin can add approvers")]
    fn only_the_admin_adds_approvers() {
        let pre = encode(&registered());
        let _ = apply(
            SaccoEffect::AddApprover {
                admin: AccountId::new([7; 32]),
                approver: AccountId::new([3; 32]),
            },
            &pre,
        );
    }

    #[test]
    fn adding_an_approver_keeps_the_shard_readable() {
        let pre = encode(&registered());
        let post = apply(
            SaccoEffect::AddApprover {
                admin: AccountId::new([2; 32]),
                approver: AccountId::new([3; 32]),
            },
            &pre,
        )
        .expect("writes");
        let sacco: Sacco = decode(&post).expect("sacco data");
        assert_eq!(
            sacco.approvers,
            vec![AccountId::new([2; 32]), AccountId::new([3; 32])]
        );
    }
}
