//! Private, bounded checkpoint persistence. The independent trusted head is
//! essential: a checksum packaged with a backup cannot establish freshness.
use super::{
    calculate, prefix, verify, AccountId, Current, Entry, Error, HoldReason, Ledger,
    RepaymentEntry, State,
};
use crate::{
    codec::{decode, encode},
    is_valid_period_label,
    transition::register::{digest, MAX_BYTES},
};

const FORMAT: &[u8; 4] = b"SAV1";
const APPROVED: &[u8; 4] = b"SAV2";
const HEADER: usize = FORMAT.len() + 2;

/// Private host metadata. Never expose this fingerprint in a public report.
pub type Head = [u8; 32];

/// One versioned private shard. Use protected storage, never a public account.
/// Every state, including an empty review, occupies exactly the same space.
pub struct Record([u8; MAX_BYTES]);

// Only approved reviews use SAV2. The frozen register already contains the
// SACCO ID, so its duplicate in Opening can be replaced by the signed digest.
#[derive(borsh::BorshSerialize, borsh::BorshDeserialize)]
struct Approved {
    program: AccountId,
    register: AccountId,
    through: u64,
    reported: u128,
    report: u64,
    snapshot: super::Register,
    version: u64,
    month: String,
    preparer: AccountId,
    last_hold: Option<(u64, HoldReason)>,
    binding: Head,
}

impl Record {
    pub(super) fn pack(state: &State) -> Result<Self, Error> {
        Self::frame(FORMAT, encode(state))
    }

    pub(super) fn approved(state: State, binding: Head) -> Result<Self, Error> {
        let data = Approved {
            program: state.program,
            register: state.register,
            through: state.opening.through,
            reported: state.opening.reported,
            report: state.report,
            snapshot: state.snapshot,
            version: state.version,
            month: state.month,
            preparer: state.active.ok_or(Error::InvalidCheckpoint)?,
            last_hold: state.last_hold,
            binding,
        };
        Self::frame(APPROVED, encode(&data))
    }

    fn frame(format: &[u8; 4], data: Vec<u8>) -> Result<Self, Error> {
        if data.len() > MAX_BYTES - HEADER {
            return Err(Error::Capacity);
        }
        let mut bytes = [0; MAX_BYTES];
        bytes[..4].copy_from_slice(format);
        bytes[4..HEADER].copy_from_slice(&(data.len() as u16).to_le_bytes());
        bytes[HEADER..HEADER + data.len()].copy_from_slice(&data);
        Ok(Self(bytes))
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    #[must_use]
    pub fn head(&self) -> Head {
        digest(self.bytes())
    }
}

/// Minimal private restart information. Recovering never advances a cutoff.
pub struct Status {
    pub active_version: Option<u64>,
    pub last_hold: Option<(u64, HoldReason)>,
    /// Historical marker only. Recheck the exact report and both signatures before use.
    pub approval_recorded: bool,
}

pub(super) fn load(
    ledger: &impl Ledger,
    current: &Current,
) -> Result<(Head, State, Option<Head>), Error> {
    let head = ledger.checkpoint_head().ok_or(Error::InvalidCheckpoint)?;
    let bytes = ledger
        .checkpoint_bytes(head)
        .ok_or(Error::InvalidCheckpoint)?;
    if bytes.len() != MAX_BYTES || digest(&bytes) != head {
        return Err(Error::InvalidCheckpoint);
    }
    let end = HEADER + usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
    if end > MAX_BYTES || bytes[end..].iter().any(|&b| b != 0) {
        return Err(Error::InvalidCheckpoint);
    }
    let data = &bytes[HEADER..end];
    let (state, binding) = if &bytes[..4] == FORMAT {
        (decode(data).map_err(|_| Error::InvalidCheckpoint)?, None)
    } else if &bytes[..4] == APPROVED {
        let saved: Approved = decode(data).map_err(|_| Error::InvalidCheckpoint)?;
        let opening = super::Opening {
            sacco: saved.snapshot.sacco,
            through: saved.through,
            reported: saved.reported,
        };
        (
            State {
                program: saved.program,
                register: saved.register,
                opening,
                report: saved.report,
                snapshot: saved.snapshot,
                version: saved.version,
                month: saved.month,
                active: Some(saved.preparer),
                last_hold: saved.last_hold,
            },
            Some(saved.binding),
        )
    } else {
        return Err(Error::InvalidCheckpoint);
    };
    current.check(&state)?;
    let through = state.opening.through;
    let settled = ledger.settled_version();
    let closed = state.last_hold.map_or(settled, |(version, _)| version);
    if through > state.snapshot.counts[0]
        || state.report > through
        || (state.report == 0) != (through == 0)
        || (through == 0) != (state.opening.reported == 0)
        || state.month.is_empty() != (state.report == 0 && state.version == 0)
        || (!state.month.is_empty() && !is_valid_period_label(&state.month))
        || (settled > 0 && state.report == 0)
        || (state.last_hold.is_some() && closed <= settled)
        || closed.checked_add(u64::from(state.active.is_some())) != Some(state.version)
        || (state.active.is_none()
            && state.last_hold.is_none()
            && through != state.snapshot.counts[0])
    {
        return Err(Error::InvalidCheckpoint);
    }
    Ok((head, state, binding))
}

pub(super) fn validate_history(
    current: &Current,
    state: &State,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<(), Error> {
    verify(&current.book, deposits, repayments)?;
    let (old, paid) = prefix(&state.snapshot, deposits, repayments)?;
    calculate(&state.snapshot, state.opening, old, paid)?;
    Ok(())
}

/// Reload from protected bytes, checking the live register, current public
/// position, full history and saved prefix. An old, missing or unverifiable
/// backup is never used as authority for a new opening.
pub fn recover(
    ledger: &impl Ledger,
    preparer: AccountId,
    deposits: &[Entry],
    repayments: &[RepaymentEntry],
) -> Result<Status, Error> {
    let current = Current::read(ledger, preparer)?;
    let (_, state, binding) = load(ledger, &current)?;
    if state.active.is_some_and(|owner| owner != preparer) {
        return Err(Error::Unauthorized);
    }
    validate_history(&current, &state, deposits, repayments)?;
    Ok(Status {
        active_version: state.active.map(|_| state.version),
        last_hold: state.last_hold,
        approval_recorded: binding.is_some(),
    })
}
