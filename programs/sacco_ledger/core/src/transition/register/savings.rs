//! Private savings pilot. Checkpoints control review, never publication.
use super::{Entry, Register, RepaymentEntry, MAX_BYTES};
use crate::{AccountId, DepositType};
use std::collections::{BTreeMap, BTreeSet};

pub mod checkpoint;

#[cfg(test)]
mod tests;

/// Combined deposit and repayment history. Never truncate to fit this pilot.
pub const MAX_ENTRIES: usize = 128;
const MIN_MEMBERS: usize = 5;

/// Last finalized savings position, held by the checkpoint state.
/// This pilot requires a complete history starting from zero.
#[derive(Clone, Copy, borsh::BorshDeserialize, borsh::BorshSerialize)]
struct Opening {
    sacco: AccountId,
    through: u64,
    reported: u128,
}

/// Private review only. Even a candidate requires reconciliation, identity
/// and disclosure review, independent signatures and settlement.
#[derive(Debug, PartialEq, Eq)]
pub enum Review {
    NoNewSavings,
    Hold,
    Candidate { increase: u128, closing: u128 },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Capacity,
    InvalidHistory,
    InvalidOpening,
    InvalidBinding,
    InvalidCheckpoint,
    NotEligible,
    Unauthorized,
    Overflow,
}

/// Verify both incoming streams before selecting savings. Bound strings
/// before cloning or encoding. The register checks the full encoded size.
fn verify(
    frozen: &Register,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<(), Error> {
    if deposits.len().saturating_add(repayments.len()) > MAX_ENTRIES {
        return Err(Error::Capacity);
    }
    let mut requests = BTreeSet::new();
    let mut receipts = BTreeSet::new();
    let mut sources = BTreeSet::new();
    let incoming = deposits
        .iter()
        .map(|entry| {
            let r = &entry.request;
            (
                r.id,
                r.receipt,
                &r.provider,
                &r.destination,
                &r.payment.reference,
                r.payment.amount,
            )
        })
        .chain(repayments.iter().map(|r| {
            (
                r.request_id,
                r.receipt,
                &r.provider,
                &r.destination,
                &r.reference,
                r.amount,
            )
        }));
    for (id, receipt, provider, destination, reference, amount) in incoming {
        if id == [0; 32]
            || amount == 0
            || [provider, destination, reference].iter().any(|s| {
                s.is_empty() || s.len() > MAX_BYTES || !s.bytes().all(|b| b.is_ascii_graphic())
            })
            || provider.bytes().any(|b| b.is_ascii_lowercase())
            || !requests.insert(id)
            || !receipts.insert(receipt)
            || !sources.insert((provider, destination, reference))
        {
            return Err(Error::InvalidHistory);
        }
    }

    let history: Vec<_> = deposits.iter().map(Entry::acceptance).collect();
    if !frozen.matches_deposits(&history) || !frozen.matches_repayments(repayments) {
        return Err(Error::InvalidHistory);
    }
    let mut counts = [0_u64; 2];
    for entry in deposits {
        let payment = &entry.request.payment;
        let category = payment.deposit_type as usize;
        counts[category] += 1;
        if payment.sacco_id != frozen.sacco || entry.category_number != counts[category] {
            return Err(Error::InvalidHistory);
        }
    }
    if counts != frozen.counts {
        return Err(Error::InvalidHistory);
    }
    Ok(())
}

/// Use the trusted frozen register and complete histories at that checkpoint.
/// Newer receipts belong to a subsequent checkpoint. Never let a submitter
/// select the snapshot or the opening pair. This helper cannot authenticate
/// their provenance or detect off-ledger payments.
///
/// # Errors
/// Reject incomplete or conflicting histories, inconsistent opening positions,
/// over-capacity inputs and sums outside the ledger amount range.
fn calculate(
    frozen: &Register,
    opening: Opening,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<Review, Error> {
    if opening.sacco != frozen.sacco || opening.through > frozen.counts[0] {
        return Err(Error::InvalidOpening);
    }
    verify(frozen, deposits, repayments)?;

    let mut prior = 0_u128;
    let mut increase = 0_u128;
    let mut members = BTreeMap::new();
    for entry in deposits {
        let payment = &entry.request.payment;
        if payment.deposit_type != DepositType::Savings {
            continue;
        }
        if entry.category_number <= opening.through {
            prior = prior.checked_add(payment.amount).ok_or(Error::Overflow)?;
        } else {
            increase = increase
                .checked_add(payment.amount)
                .ok_or(Error::Overflow)?;
            let member = members.entry(payment.member_id).or_insert(0_u128);
            *member = member.checked_add(payment.amount).ok_or(Error::Overflow)?;
        }
    }
    if prior != opening.reported {
        return Err(Error::InvalidOpening);
    }
    if members.is_empty() {
        return Ok(Review::NoNewSavings);
    }
    let closing = prior.checked_add(increase).ok_or(Error::Overflow)?;
    // floor(2 * increase / 5), without overflowing at u128::MAX.
    let cap = (increase / 5) * 2 + (increase % 5) * 2 / 5;
    if members.len() < MIN_MEMBERS || members.values().any(|&amount| amount > cap) {
        return Ok(Review::Hold);
    }
    Ok(Review::Candidate { increase, closing })
}
