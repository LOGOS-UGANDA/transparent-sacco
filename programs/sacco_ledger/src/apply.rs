//! Effect application: decode the shard, run the transition, hand back the new bytes.

use sacco_ledger_core::effect::Effect;
use sacco_ledger_core::transition;

/// Applies one effect to one shard's pre-data. `None` keeps the shard unchanged.
#[must_use]
pub fn apply(effect: Effect, pre: &[u8]) -> Option<Vec<u8>> {
    match effect {
        Effect::ReportingPosition(change) => Some(change.apply(pre)),
        Effect::GroupedTotals { opening, increases } => {
            crate::reporting::totals(pre, opening, increases)
        }
        Effect::GroupedReport(data) => {
            assert!(pre.is_empty(), "Report already published");
            Some(data)
        }
        Effect::RosterAnchor {
            binding,
            initialize,
        } => transition::register::bind(pre, binding, initialize),
        Effect::Roster {
            sacco,
            identity,
            previous,
            initialize,
        } => transition::roster::append(pre, sacco, identity, previous, initialize),
        Effect::DepositAnchor { binding, enroll } => {
            transition::register::bind(pre, binding, enroll)
        }
        Effect::DisbursementReceipt(entry) => {
            transition::register::disbursement_receipt(pre, &entry)
        }
        Effect::DisbursementRegister {
            entry,
            history,
            enroll,
        } => transition::register::record_disbursement(pre, &entry, &history, enroll),
        Effect::PrivateReceipt(entry) => transition::register::receipt(pre, &entry),
        Effect::DepositRegister {
            entry,
            history,
            enroll,
            repayments,
        } => {
            transition::register::accept_with_repayments(pre, *entry, &history, enroll, &repayments)
        }
        Effect::RepaymentReceipt(entry) => transition::register::repayment_receipt(pre, &entry),
        Effect::RepaymentRegister {
            entry,
            history,
            deposits,
        } => transition::register::record_repayment(pre, &entry, &history, &deposits),
        Effect::Config(effect) => transition::config::apply(effect, pre),
        Effect::Sacco(effect) => transition::sacco::apply(effect, pre),
        Effect::Member(effect) => transition::member::apply(effect, pre),
        Effect::Deposit(effect) => transition::deposit::apply(effect, pre),
        Effect::Loan(effect) => transition::loan::apply(effect, pre),
        Effect::Expense(effect) => transition::expense::apply(effect, pre),
        Effect::Summary(effect) => transition::summary::apply(effect, pre),
    }
}
