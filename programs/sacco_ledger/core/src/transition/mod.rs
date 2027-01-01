//! Pure per-shard transitions. Each module applies one effect kind to one shard.

pub mod config;
pub mod deposit;
pub mod expense;
pub mod loan;
pub mod member;
pub mod register;
pub mod roster;
pub mod sacco;
pub mod summary;
