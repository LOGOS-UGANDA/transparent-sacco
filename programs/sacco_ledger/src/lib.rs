//! Transparent SACCO ledger program logic — the attestation model.
//!
//! Pure state transitions over shard bytes, no I/O. Value never moves on chain:
//! deposits, loans and expenses are recorded and approved; the chain is the
//! tamper-evident record.

pub mod apply;
#[cfg(target_os = "linux")]
pub mod checkpoint_store;
pub mod plan;
mod reporting;

pub use apply::apply;
pub use plan::plan;
pub use sacco_ledger_core as core;
