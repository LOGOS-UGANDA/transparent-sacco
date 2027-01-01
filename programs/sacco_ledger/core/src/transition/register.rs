//! Shared private register for deposits, disbursements and repayments. The caller must load the one trusted register for
//! the SACCO, together with its private receipt history in acceptance order.
//! Never put the history, register or errors containing account IDs on a public shard.

use crate::{codec::encode, AccountId, Deposit, DepositType};
use borsh::{BorshDeserialize, BorshSerialize};
use risc0_zkvm::sha::{Impl, Sha256 as _};

pub mod savings;

/// One program shard under the standard pad. Reject larger records before writing.
/// Multiple nonempty shards require a separate wallet-level size check.
pub(super) const MAX_BYTES: usize = 359;

#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Request {
    pub id: [u8; 32],
    pub provider: String,
    pub destination: String,
    pub receipt: AccountId,
    pub payment: Deposit,
}

/// The register commits to the original acceptance. Only the receipt copy
/// can subsequently have its confirmation bit set. See Entry::acceptance.
#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Entry {
    pub request: Request,
    pub category_number: u64,
}

#[derive(Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Register {
    sacco: AccountId,
    tip: [u8; 32],
    counts: [u64; 2],
    // Independent category, kept across every subsequent deposit.
    disbursements: CategoryLog,
    repayments: CategoryLog,
    reporting: Option<Box<savings::grouped::ledger::Position>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidPayment,
    WrongSacco,
    ConflictingRequest,
    DuplicateSource,
    ReceiptInUse,
    InvalidHistory,
    StaleSequence,
    Capacity,
}

pub enum Decision {
    /// Return the original result without applying any balance changes.
    Replay {
        receipt: AccountId,
        category_number: u64,
    },
    /// Persist both records atomically with the balance change.
    Append {
        register: Register,
        entry: Box<Entry>,
    },
}

fn link(previous: [u8; 32], entry: &Entry) -> [u8; 32] {
    let encoded = encode(&(b"sacco/deposit/v1", previous, entry));
    Impl::hash_bytes(&encoded)
        .as_bytes()
        .try_into()
        .expect("SHA-256 digest")
}

fn normalize(value: &mut String) -> Result<(), Error> {
    // Only accept unambiguous ASCII identifiers. Keep case and punctuation
    // significant unless a provider-specific rule establishes equivalence.
    *value = value.trim().to_owned();
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Error::InvalidPayment);
    }
    Ok(())
}

impl Register {
    /// For enrollment only. Missing history must never initialize a fresh book.
    #[must_use]
    pub fn new(sacco: AccountId) -> Self {
        Self {
            sacco,
            tip: [0; 32],
            counts: [0; 2],
            disbursements: CategoryLog::default(),
            repayments: CategoryLog::default(),
            reporting: None,
        }
    }

    fn matches_deposits(&self, history: &[Entry]) -> bool {
        let mut tip = [0; 32];
        if self.counts[0].checked_add(self.counts[1]) != Some(history.len() as u64) {
            return false;
        }
        for entry in history {
            if encode(entry).len() > MAX_BYTES {
                return false;
            }
            tip = link(tip, entry);
        }
        if tip != self.tip {
            return false;
        }
        true
    }

    /// Check the entire private history against the trusted tip, even on a retry.
    /// Each entry is stored separately. A caller cannot skip an older receipt,
    /// swap in another branch of history or reset the counter at a page boundary.
    pub fn check(
        &self,
        history: &[Entry],
        mut request: Request,
        expected: u64,
    ) -> Result<Decision, Error> {
        let payment = &mut request.payment;
        if payment.sacco_id != self.sacco {
            return Err(Error::WrongSacco);
        }
        if request.id == [0; 32] || payment.amount == 0 || payment.confirmed_by_member {
            return Err(Error::InvalidPayment);
        }
        normalize(&mut request.provider)?;
        request.provider.make_ascii_uppercase();
        normalize(&mut request.destination)?;
        normalize(&mut payment.reference)?;
        let category = match payment.deposit_type {
            DepositType::Savings => 0,
            DepositType::ShareCapital => 1,
        };
        if !self.matches_deposits(history) {
            return Err(Error::InvalidHistory);
        }
        for entry in history {
            let old = &entry.request;
            if old.id == request.id {
                return if old == &request {
                    Ok(Decision::Replay {
                        receipt: old.receipt,
                        category_number: entry.category_number,
                    })
                } else {
                    Err(Error::ConflictingRequest)
                };
            }
            if old.provider == request.provider
                && old.destination == request.destination
                && old.payment.reference == request.payment.reference
            {
                return Err(Error::DuplicateSource);
            }
            if old.receipt == request.receipt {
                return Err(Error::ReceiptInUse);
            }
        }
        let number = self.counts[category]
            .checked_add(1)
            .ok_or(Error::Capacity)?;
        if number != expected {
            return Err(Error::StaleSequence);
        }
        let entry = Entry {
            request,
            category_number: number,
        };
        if encode(&entry).len() > MAX_BYTES {
            return Err(Error::Capacity);
        }
        let mut register = self.clone();
        register.counts[category] = number;
        register.tip = link(self.tip, &entry);
        Ok(Decision::Append {
            register,
            entry: Box::new(entry),
        })
    }
}

/// Borsh payload for RecordDeposit. The three keys describe regular private
/// accounts in member, receipt and register order. No secret keys are sent.
#[derive(Clone, BorshSerialize, BorshDeserialize)]
pub struct PrivateAccount {
    pub nullifier: nssa_core::NullifierPublicKey,
    pub viewing: nssa_core::encryption::ViewingPublicKey,
    pub identifier: nssa_core::Identifier,
}

impl PrivateAccount {
    #[must_use]
    pub fn id(&self) -> AccountId {
        assert_eq!(
            self.viewing.to_bytes().len(),
            nssa_core::encryption::ViewingPublicKey::LEN
        );
        AccountId::for_regular_private_account(&self.nullifier, &self.viewing, self.identifier)
    }
}

#[derive(Clone, BorshSerialize, BorshDeserialize)]
pub struct DepositContextV1 {
    pub accounts: [PrivateAccount; 3],
    pub enroll: bool,
    pub request_id: [u8; 32],
    pub provider: String,
    pub destination: String,
    pub expected: u64,
    pub history: Vec<Entry>,
}

#[must_use]
pub fn digest(bytes: &[u8]) -> [u8; 32] {
    Impl::hash_bytes(bytes)
        .as_bytes()
        .try_into()
        .expect("SHA-256 digest")
}

/// The public anchor's location depends only on the program and SACCO.
/// Two independent wallets cannot choose different anchors.
#[must_use]
pub fn anchor_id(program: AccountId, sacco: AccountId) -> AccountId {
    let seed = digest(&encode(&(b"sacco/deposit/anchor/v1", sacco)));
    AccountId::for_public_pda(&program, &nssa_core::program::PdaSeed::new(seed))
}

#[must_use]
pub fn commitment(sacco: AccountId, register: AccountId) -> [u8; 32] {
    digest(&encode(&(b"sacco/deposit/binding/v1", sacco, register)))
}

#[must_use]
pub fn bind(pre: &[u8], binding: [u8; 32], enroll: bool) -> Option<Vec<u8>> {
    if enroll {
        assert!(pre.is_empty(), "Register already enrolled");
        return Some(binding.to_vec());
    }
    assert_eq!(pre, binding, "Register binding missing or incorrect");
    None
}

/// Register writes are staged with the credit and the new immutable receipt.
/// A replay is a client lookup only. Reject it here to roll back all effects.
#[must_use]
pub fn accept(pre: &[u8], entry: Entry, history: &[Entry], enroll: bool) -> Option<Vec<u8>> {
    accept_with_repayments(pre, entry, history, enroll, &[])
}

#[must_use]
pub fn accept_with_repayments(
    pre: &[u8],
    entry: Entry,
    history: &[Entry],
    enroll: bool,
    repayments: &[RepaymentEntry],
) -> Option<Vec<u8>> {
    let book = load(pre, entry.request.payment.sacco_id, enroll);
    assert!(
        book.matches_repayments(repayments),
        "Invalid repayment history"
    );
    assert!(
        !repayments.iter().any(|r| r.conflicts_with(&entry.request)),
        "Payment already used for repayment"
    );
    let decision = book
        .check(history, entry.request.clone(), entry.category_number)
        .expect("Deposit register rejected payment");
    let Decision::Append {
        register,
        entry: accepted,
    } = decision
    else {
        panic!("Deposit already recorded");
    };
    assert!(*accepted == entry, "Use canonical payment identifiers");
    Some(encode(&register))
}

#[must_use]
pub fn receipt(pre: &[u8], entry: &Entry) -> Option<Vec<u8>> {
    assert!(pre.is_empty(), "Deposit account must be uninitialized");
    let data = encode(entry);
    assert!(
        data.len() <= MAX_BYTES,
        "Receipt exceeds private shard budget"
    );
    Some(data)
}

/// Accept the original fixed-length deposit-only layout without resetting
/// the deposit chain. Never fall back to an empty book on malformed data.
fn load(pre: &[u8], sacco: AccountId, enroll: bool) -> Register {
    if enroll {
        assert!(pre.is_empty(), "Register must be new");
        return Register::new(sacco);
    }
    if let Ok(book) = crate::codec::decode::<Register>(pre) {
        return book;
    }
    // Before reporting, all four streams occupied exactly 160 bytes.
    if let Ok((sacco, tip, counts, disbursements, repayments)) =
        crate::codec::decode::<(AccountId, [u8; 32], [u64; 2], CategoryLog, CategoryLog)>(pre)
    {
        return Register {
            sacco,
            tip,
            counts,
            disbursements,
            repayments,
            reporting: None,
        };
    }
    // Previous layouts were exactly 120 bytes (with disbursements) or
    // 80 bytes (deposits only). Decode whole records, never a prefix.
    let (sacco, tip, counts, disbursements) =
        crate::codec::decode::<(AccountId, [u8; 32], [u64; 2], CategoryLog)>(pre).unwrap_or_else(
            |_| {
                let (owner, tip, counts) =
                    crate::codec::decode(pre).expect("Missing private register");
                (owner, tip, counts, CategoryLog::default())
            },
        );
    Register {
        sacco,
        tip,
        counts,
        disbursements,
        repayments: CategoryLog::default(),
        reporting: None,
    }
}

#[derive(Clone, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
struct CategoryLog {
    count: u64,
    tip: [u8; 32],
}

/// Private off-chain transfer details. The loan itself holds the evidence CID.
#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Transfer {
    pub request_id: [u8; 32],
    pub provider: String,
    pub destination: String,
    pub reference: String,
    pub principal: u128,
}

#[derive(Clone, BorshSerialize, BorshDeserialize)]
pub struct DisbursementV1 {
    /// Member, loan, new receipt and the single shared register.
    pub accounts: [PrivateAccount; 4],
    pub transfer: Transfer,
    pub evidence_cid: String,
    pub enroll: bool,
    pub expected: u64,
    pub history: Vec<DisbursementEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct DisbursementEntry {
    pub sacco: AccountId,
    pub member: AccountId,
    pub loan: AccountId,
    pub receipt: AccountId,
    pub recorder: AccountId,
    pub transfer: Transfer,
    pub category_number: u64,
}

impl DisbursementEntry {
    fn link(&self, previous: [u8; 32]) -> [u8; 32] {
        digest(&encode(&(b"sacco/disbursement/v1", previous, self)))
    }
}

impl Register {
    /// Verify a complete ordered list of the SACCO's pending and historical
    /// disbursements independently of the deposit chains.
    #[must_use]
    pub fn matches_disbursements(&self, history: &[DisbursementEntry]) -> bool {
        if self.disbursements.count != history.len() as u64 {
            return false;
        }
        let mut tip = [0; 32];
        for (i, old) in history.iter().enumerate() {
            if old.category_number != i as u64 + 1
                || old.sacco != self.sacco
                || encode(old).len() > MAX_BYTES
            {
                return false;
            }
            tip = old.link(tip);
        }
        tip == self.disbursements.tip
    }
}

#[must_use]
pub fn record_disbursement(
    pre: &[u8],
    entry: &DisbursementEntry,
    history: &[DisbursementEntry],
    enroll: bool,
) -> Option<Vec<u8>> {
    let mut book = load(pre, entry.sacco, enroll);
    assert!(book.sacco == entry.sacco, "Wrong register owner");
    assert!(
        book.matches_disbursements(history),
        "Invalid disbursement history"
    );
    let t = &entry.transfer;
    assert!(
        t.request_id != [0; 32] && t.principal > 0,
        "Invalid transfer"
    );
    for id in [&t.provider, &t.destination, &t.reference] {
        assert!(
            !id.is_empty() && id.bytes().all(|b| b.is_ascii_graphic()),
            "Invalid transfer identifier"
        );
    }
    assert!(
        t.provider == t.provider.to_ascii_uppercase(),
        "Use canonical provider"
    );
    assert!(
        encode(entry).len() <= MAX_BYTES,
        "Disbursement receipt exceeds private shard budget"
    );
    for prior in history {
        let prev = &prior.transfer;
        assert!(
            prev.request_id != t.request_id,
            "Disbursement request already recorded"
        );
        assert!(
            prior.loan != entry.loan && prior.receipt != entry.receipt,
            "Loan or receipt already recorded"
        );
        assert!(
            prev.provider != t.provider
                || prev.destination != t.destination
                || prev.reference != t.reference,
            "Transfer already recorded"
        );
    }
    let log = &mut book.disbursements;
    log.count = log
        .count
        .checked_add(1)
        .expect("Disbursement sequence exhausted");
    assert!(
        entry.category_number == log.count,
        "Stale disbursement sequence"
    );
    log.tip = entry.link(log.tip);
    Some(encode(&book))
}

#[must_use]
pub fn disbursement_receipt(pre: &[u8], entry: &DisbursementEntry) -> Option<Vec<u8>> {
    assert!(pre.is_empty(), "Disbursement receipt already in use");
    let data = encode(entry);
    assert!(
        data.len() <= MAX_BYTES,
        "Disbursement receipt exceeds private shard budget"
    );
    Some(data)
}

/// Extension of the existing deposit payload, needed after the first
/// repayment so the same incoming money cannot also be counted as savings.
#[derive(Clone, BorshSerialize, BorshDeserialize)]
pub struct DepositWithRepayments {
    pub deposit: DepositContextV1,
    pub repayments: Vec<RepaymentEntry>,
}

#[derive(Clone, BorshSerialize, BorshDeserialize)]
pub struct RepaymentV1 {
    /// Member, loan, new private receipt and already enrolled register.
    pub accounts: [PrivateAccount; 4],
    pub request_id: [u8; 32],
    pub provider: String,
    pub destination: String,
    pub reference: String,
    pub amount: u128,
    pub expected: u64,
    pub history: Vec<RepaymentEntry>,
    /// Original acceptances, without subsequent member confirmations.
    pub deposits: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct RepaymentEntry {
    pub sacco: AccountId,
    pub member: AccountId,
    pub loan: AccountId,
    pub receipt: AccountId,
    pub recorder: AccountId,
    pub category_number: u64,
    pub request_id: [u8; 32],
    pub provider: String,
    pub destination: String,
    pub reference: String,
    pub amount: u128,
}

impl RepaymentEntry {
    fn link(&self, previous: [u8; 32]) -> [u8; 32] {
        digest(&encode(&(b"sacco/repayment/v1", previous, self)))
    }

    fn conflicts_with(&self, deposit: &Request) -> bool {
        self.request_id == deposit.id
            || self.receipt == deposit.receipt
            || (self.provider == deposit.provider
                && self.destination == deposit.destination
                && self.reference == deposit.payment.reference)
    }
}

impl Register {
    #[must_use]
    pub fn matches_repayments(&self, history: &[RepaymentEntry]) -> bool {
        if self.repayments.count != history.len() as u64 {
            return false;
        }
        let mut tip = [0; 32];
        for (index, entry) in history.iter().enumerate() {
            if entry.sacco != self.sacco
                || entry.category_number != index as u64 + 1
                || encode(entry).len() > MAX_BYTES
            {
                return false;
            }
            tip = entry.link(tip);
        }
        tip == self.repayments.tip
    }
}

#[must_use]
pub fn repayment_receipt(pre: &[u8], entry: &RepaymentEntry) -> Option<Vec<u8>> {
    assert!(pre.is_empty(), "Repayment receipt already in use");
    let data = encode(entry);
    assert!(
        data.len() <= MAX_BYTES,
        "Repayment receipt exceeds private shard budget"
    );
    Some(data)
}

#[must_use]
pub fn record_repayment(
    pre: &[u8],
    entry: &RepaymentEntry,
    history: &[RepaymentEntry],
    deposits: &[Entry],
) -> Option<Vec<u8>> {
    let mut book = load(pre, entry.sacco, false);
    assert!(book.sacco == entry.sacco, "Wrong register owner");
    assert!(
        book.matches_repayments(history),
        "Invalid repayment history"
    );
    assert!(book.matches_deposits(deposits), "Invalid deposit history");
    assert!(
        entry.amount > 0 && entry.request_id != [0; 32],
        "Invalid repayment"
    );
    assert!(
        encode(entry).len() <= MAX_BYTES,
        "Repayment receipt exceeds private shard budget"
    );
    for id in [&entry.provider, &entry.destination, &entry.reference] {
        assert!(
            !id.is_empty() && id.bytes().all(|b| b.is_ascii_graphic()),
            "Invalid repayment identifier"
        );
    }
    assert!(
        entry.provider == entry.provider.to_ascii_uppercase(),
        "Use canonical provider"
    );
    assert!(
        !deposits.iter().any(|d| entry.conflicts_with(&d.request)),
        "Payment already used for deposit"
    );
    for old in history {
        assert!(
            old.request_id != entry.request_id && old.receipt != entry.receipt,
            "Repayment request or receipt already used"
        );
        assert!(
            old.provider != entry.provider
                || old.destination != entry.destination
                || old.reference != entry.reference,
            "Repayment transfer already recorded"
        );
    }
    let log = &mut book.repayments;
    log.count = log
        .count
        .checked_add(1)
        .expect("Repayment sequence exhausted");
    assert!(
        entry.category_number == log.count,
        "Stale repayment sequence"
    );
    log.tip = entry.link(log.tip);
    Some(encode(&book))
}
