//! The deposit shard: one attested off-chain payment.

use super::register::{digest, Entry, PrivateAccount, MAX_BYTES};
use crate::codec::{decode, encode};
use crate::effect::DepositEffect;
use crate::AccountId;
use borsh::{BorshDeserialize, BorshSerialize};

/// Private receipt, member and identity descriptors, in that order.
/// Repeat the member descriptor for a merged identity, with only two mentions.
#[derive(Clone, BorshSerialize, BorshDeserialize)]
pub struct ConfirmationV1 {
    pub accounts: [PrivateAccount; 3],
    pub sacco: AccountId,
    /// Fingerprint of the unconfirmed receipt reviewed by the member.
    pub expected: [u8; 32],
}

impl Entry {
    #[must_use]
    pub fn confirmation_digest(&self) -> [u8; 32] {
        digest(&encode(&(b"sacco/deposit/confirm/v1", self)))
    }

    /// Recover the exact acceptance bytes for register history and replay.
    /// Never use this projection to determine whether a member confirmed.
    #[must_use]
    pub fn acceptance(&self) -> Self {
        let mut original = self.clone();
        original.request.payment.confirmed_by_member = false;
        original
    }
}

/// Applies a deposit effect to the deposit shard.
#[must_use]
pub fn apply(effect: DepositEffect, pre: &[u8]) -> Option<Vec<u8>> {
    match effect {
        DepositEffect::Init(deposit) => {
            assert!(pre.is_empty(), "Deposit account must be uninitialized");
            assert!(
                !deposit.reference.is_empty(),
                "Deposit reference must not be empty"
            );
            assert!(deposit.amount > 0, "Deposit amount must be greater than 0");
            Some(encode(&deposit))
        }
        DepositEffect::Confirm {
            receipt,
            member,
            sacco,
            expected,
        } => {
            assert!(
                pre.len() <= MAX_BYTES,
                "Receipt exceeds private shard budget"
            );
            let mut entry: Entry = decode(pre).expect("Expected a private receipt");
            let payment = &entry.request.payment;
            assert!(entry.request.receipt == receipt, "Wrong receipt account");
            assert!(payment.member_id == member, "Wrong receipt member");
            assert!(payment.sacco_id == sacco, "Wrong receipt SACCO");
            assert!(!payment.confirmed_by_member, "Deposit already confirmed");
            assert!(
                entry.confirmation_digest() == expected,
                "Receipt does not match approval"
            );
            entry.request.payment.confirmed_by_member = true;
            Some(encode(&entry))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{transition::register::Request, Deposit, DepositType};

    fn pending() -> Entry {
        Entry {
            request: Request {
                id: [7; 32],
                provider: "MTN".into(),
                destination: "merchant-1".into(),
                receipt: AccountId::new([7; 32]),
                payment: Deposit {
                    sacco_id: AccountId::new([1; 32]),
                    member_id: AccountId::new([6; 32]),
                    amount: 100,
                    deposit_type: DepositType::Savings,
                    reference: "MPZA-1".into(),
                    recorded_by: AccountId::new([2; 32]),
                    confirmed_by_member: false,
                },
            },
            category_number: 1,
        }
    }

    fn approve(entry: &Entry) -> DepositEffect {
        DepositEffect::Confirm {
            receipt: entry.request.receipt,
            member: entry.request.payment.member_id,
            sacco: entry.request.payment.sacco_id,
            expected: entry.confirmation_digest(),
        }
    }

    #[test]
    fn exact_capacity_confirmation_preserves_history_and_size() {
        let mut entry = pending();
        let remaining = MAX_BYTES - encode(&entry).len();
        entry
            .request
            .payment
            .reference
            .push_str(&"x".repeat(remaining));
        let post = apply(approve(&entry), &encode(&entry)).expect("confirmed");
        assert_eq!(post.len(), MAX_BYTES);
        let confirmed: Entry = decode(&post).expect("receipt");
        assert!(confirmed.request.payment.confirmed_by_member);
        assert_eq!(confirmed.acceptance(), entry);
    }

    #[test]
    #[should_panic(expected = "Receipt does not match approval")]
    fn changing_amount_invalidates_approval() {
        let mut entry = pending();
        let approval = approve(&entry);
        entry.request.payment.amount += 1;
        let _ = apply(approval, &encode(&entry));
    }
}
