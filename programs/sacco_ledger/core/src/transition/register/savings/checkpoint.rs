//! Trusted local ledger adapter for the savings pilot.
//! The adapter owns the private state and provides one exclusive finalized view.
//! Never implement these reads with values supplied by the report preparer.
use super::{calculate, verify, Entry, Error, Opening, Register, RepaymentEntry, Review};
use crate::transition::register::{anchor_id, commitment};
use borsh::{BorshDeserialize, BorshSerialize};

pub mod approval;
mod recovery;
use crate::{codec::decode, is_approver, is_valid_period_label, AccountId, Sacco};
pub use recovery::{recover, Head, Record, Status};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    pub program: AccountId,
    pub sacco: AccountId,
    pub register: AccountId,
}

/// The trusted host supplies the current program's shards, verified authorizations
/// and last settled report number. It must serialize access to a single private
/// state per SACCO. Returning None for missing state blocks every operation.
pub trait Ledger {
    fn scope(&self) -> Scope;
    fn shard(&self, id: AccountId) -> Vec<u8>;
    fn authorized(&self, id: AccountId) -> bool;
    fn report_number(&self) -> u64;
    /// Private review version consumed by the latest local release.
    /// A reconciled opening starts at zero.
    fn settled_version(&self) -> u64 {
        0
    }
    /// Some only at the agreed monthly freeze, from the host's schedule.
    fn scheduled_month(&self) -> Option<&str>;
    /// Read independently of any backup. Never reconstruct this from local bytes.
    fn checkpoint_head(&self) -> Option<Head>;
    /// Private storage only. Bound reads to one program shard.
    fn checkpoint_bytes(&self, head: Head) -> Option<Vec<u8>>;
    /// Atomically compare the authoritative head and persist the replacement
    /// and its new head. On conflict or failure return an error, never success.
    fn commit_checkpoint(&mut self, expected: Head, next: Record) -> Result<(), Error>;
}

/// Private host state. The last snapshot remains a required prefix even after
/// a hold. Only a future settlement may change the opening or report number.
#[derive(BorshSerialize, BorshDeserialize)]
struct State {
    program: AccountId,
    register: AccountId,
    opening: Opening,
    report: u64,
    snapshot: Register,
    version: u64,
    month: String,
    active: Option<AccountId>,
    last_hold: Option<(u64, HoldReason)>,
}

#[derive(Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum HoldReason {
    NoActivity,
    Privacy,
    Reconciliation,
}

impl Record {
    /// Trusted setup only, using the full register at the previously reconciled
    /// cutoff. For a verified zero opening use Register::new(sacco) privately.
    /// Never invoke this to recover missing reporting state.
    pub fn from_finalized(
        scope: Scope,
        report: u64,
        month: Option<&str>,
        reported: u128,
        snapshot: Register,
    ) -> Result<Self, Error> {
        let through = snapshot.counts[0];
        if snapshot.sacco != scope.sacco
            || report > through
            || (report == 0) != month.is_none()
            || month.is_some_and(|m| !is_valid_period_label(m))
            || (report == 0) != (through == 0)
            || (through == 0) != (reported == 0)
        {
            return Err(Error::InvalidOpening);
        }
        Self::pack(&State {
            program: scope.program,
            register: scope.register,
            opening: Opening {
                sacco: scope.sacco,
                through,
                reported,
            },
            report,
            snapshot,
            version: 0,
            month: month.unwrap_or_default().to_owned(),
            active: None,
            last_hold: None,
        })
    }
}

struct Current {
    scope: Scope,
    book: Register,
    public: Sacco,
    reported: u128,
    report: u64,
}

impl Current {
    fn read(ledger: &impl Ledger, preparer: AccountId) -> Result<Self, Error> {
        let scope = ledger.scope();
        let Scope {
            program,
            sacco,
            register,
        } = scope;
        let anchor = anchor_id(program, sacco);
        if sacco == register
            || anchor == register
            || anchor == sacco
            || [sacco, register, anchor].contains(&preparer)
            || ledger.shard(anchor) != commitment(sacco, register)
        {
            return Err(Error::InvalidBinding);
        }
        let bytes = ledger.shard(sacco);
        let data = bytes
            .strip_prefix(crate::transition::sacco::GROUPED)
            .unwrap_or(&bytes);
        let public: Sacco = decode(data).map_err(|_| Error::InvalidBinding)?;
        if !public.is_active
            || !public.is_verified
            || !is_approver(&public, &preparer)
            || !ledger.authorized(preparer)
            || !ledger.authorized(register)
        {
            return Err(Error::Unauthorized);
        }
        // Require the exact current layout. Reporting never enrolls or upgrades.
        let book: Register = decode(&ledger.shard(register)).map_err(|_| Error::InvalidHistory)?;
        if book.sacco != sacco {
            return Err(Error::InvalidBinding);
        }
        Ok(Self {
            scope,
            book,
            reported: public.total_deposits_savings,
            public,
            report: ledger.report_number(),
        })
    }

    fn check(&self, state: &State) -> Result<(), Error> {
        if state.program != self.scope.program
            || state.register != self.scope.register
            || state.opening.sacco != self.scope.sacco
            || state.snapshot.sacco != self.scope.sacco
        {
            return Err(Error::InvalidBinding);
        }
        if state.opening.reported != self.reported || state.report != self.report {
            return Err(Error::InvalidOpening);
        }
        Ok(())
    }
}

/// Restrict both streams to a saved snapshot only after verifying the entire
/// current history. A matching length alone cannot establish ancestry.
fn prefix<'a>(
    snapshot: &Register,
    deposits: &'a [Entry],
    repayments: &'a [RepaymentEntry],
) -> Result<(&'a [Entry], &'a [RepaymentEntry]), Error> {
    let end = snapshot.counts[0]
        .checked_add(snapshot.counts[1])
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(Error::InvalidHistory)?;
    let paid = usize::try_from(snapshot.repayments.count).map_err(|_| Error::InvalidHistory)?;
    Ok((
        deposits.get(..end).ok_or(Error::InvalidHistory)?,
        repayments.get(..paid).ok_or(Error::InvalidHistory)?,
    ))
}

/// Save the whole current register. No end number, opening or month can be
/// selected by a report request. Any failure leaves the prior state intact.
pub fn freeze(
    ledger: &mut impl Ledger,
    preparer: AccountId,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<u64, Error> {
    let current = Current::read(ledger, preparer)?;
    let month = ledger
        .scheduled_month()
        .filter(|m| is_valid_period_label(m))
        .ok_or(Error::InvalidCheckpoint)?
        .to_owned();
    let (head, mut state, _) = recovery::load(ledger, &current)?;
    if state.active.is_some() || month <= state.month {
        return Err(Error::InvalidCheckpoint);
    }
    // Reconstruct both the complete new position and the prior saved history.
    calculate(&current.book, state.opening, deposits, repayments)?;
    let (old, paid) = prefix(&state.snapshot, deposits, repayments)?;
    verify(&state.snapshot, old, paid)?;
    let version = state.version.checked_add(1).ok_or(Error::Overflow)?;
    state.version = version;
    state.snapshot = current.book;
    state.month = month;
    state.active = Some(preparer);
    ledger.commit_checkpoint(head, Record::pack(&state)?)?;
    Ok(version)
}

/// Recheck authorization, opening and live history on every retry. New rows
/// must extend the frozen history but cannot change the candidate.
pub fn review(
    ledger: &mut impl Ledger,
    preparer: AccountId,
    version: u64,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<Review, Error> {
    let current = Current::read(ledger, preparer)?;
    let (_, state, _) = recovery::load(ledger, &current)?;
    if state.active != Some(preparer) || version != state.version {
        return Err(Error::InvalidCheckpoint);
    }
    verify(&current.book, deposits, repayments)?;
    let (frozen, paid) = prefix(&state.snapshot, deposits, repayments)?;
    calculate(&state.snapshot, state.opening, frozen, paid)
}

/// End a review without consuming any savings or permitting another freeze
/// for that month. The reason stays private and the old version becomes unusable.
pub fn carry(
    ledger: &mut impl Ledger,
    preparer: AccountId,
    version: u64,
    reason: HoldReason,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<(), Error> {
    let current = Current::read(ledger, preparer)?;
    let (head, mut state, _) = recovery::load(ledger, &current)?;
    if state.active != Some(preparer) || version != state.version {
        return Err(Error::InvalidCheckpoint);
    }
    recovery::validate_history(&current, &state, deposits, repayments)?;
    if matches!(reason, HoldReason::NoActivity) && state.snapshot.counts[0] != state.opening.through
    {
        return Err(Error::InvalidCheckpoint);
    }
    state.last_hold = Some((version, reason));
    state.active = None;
    ledger.commit_checkpoint(head, Record::pack(&state)?)
}
