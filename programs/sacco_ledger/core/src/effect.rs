//! Effects: one per mutated shard, Borsh-encoded inside `ShardEffect`.

use borsh::{BorshDeserialize, BorshSerialize};

use crate::{AccountId, Deposit, DepositType, ProgramConfigVersion, Totals};

/// Every effect a `sacco_ledger` instruction can emit.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Effect {
    Config(ConfigEffect),
    Sacco(SaccoEffect),
    Member(MemberEffect),
    Deposit(DepositEffect),
    Loan(LoanEffect),
    Expense(ExpenseEffect),
    Summary(SummaryEffect),
    DepositAnchor {
        binding: [u8; 32],
        enroll: bool,
    },
    PrivateReceipt(Box<crate::transition::register::Entry>),
    DepositRegister {
        entry: Box<crate::transition::register::Entry>,
        history: Vec<crate::transition::register::Entry>,
        repayments: Vec<crate::transition::register::RepaymentEntry>,
        enroll: bool,
    },
    RosterAnchor {
        binding: [u8; 32],
        initialize: bool,
    },
    Roster {
        sacco: AccountId,
        identity: AccountId,
        previous: Vec<AccountId>,
        initialize: bool,
    },
    DisbursementReceipt(Box<crate::transition::register::DisbursementEntry>),
    DisbursementRegister {
        entry: Box<crate::transition::register::DisbursementEntry>,
        history: Vec<crate::transition::register::DisbursementEntry>,
        enroll: bool,
    },
    RepaymentReceipt(Box<crate::transition::register::RepaymentEntry>),
    RepaymentRegister {
        entry: Box<crate::transition::register::RepaymentEntry>,
        history: Vec<crate::transition::register::RepaymentEntry>,
        deposits: Vec<crate::transition::register::Entry>,
    },
    ReportingPosition(Box<crate::transition::register::savings::grouped::ledger::Advance>),
    GroupedTotals {
        opening: [u8; 32],
        increases: [Option<u128>; 4],
    },
    GroupedReport(Vec<u8>),
}

/// Effects on the singleton config shard.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum ConfigEffect {
    Init { version: ProgramConfigVersion },
}

/// Effects on a SACCO shard.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum SaccoEffect {
    Register {
        name: String,
        registration_number: String,
        treasury: AccountId,
        admin: AccountId,
    },
    Verify {
        /// In v1 the admin verifies its own SACCO; the field is named for what
        /// it is, not for a registrar role that does not exist yet.
        admin: AccountId,
    },
    AddApprover {
        admin: AccountId,
        approver: AccountId,
    },
    AddSupervisor {
        admin: AccountId,
        supervisor: AccountId,
    },
    AddMember {
        admin: AccountId,
        legacy: Option<[u8; 32]>,
    },
    RecordDeposit {
        recorder: AccountId,
        enroll: bool,
    },
    AuthorizeProposal {
        required_approvals: u8,
    },
    AuthorizeApprover {
        approver: AccountId,
    },
    DisburseLoan {
        approver: AccountId,
        enroll: bool,
    },
    RecordRepayment {
        approver: AccountId,
    },
    ProposeExpense {
        proposer: AccountId,
        amount: u128,
        required_approvals: u8,
    },
    ExecuteExpense {
        approver: AccountId,
        amount: u128,
    },
    HoldTotals {
        label: String,
        totals: Totals,
        poster: AccountId,
    },
    SetRequiredApprovals {
        admin: AccountId,
        required_approvals: u8,
    },
    /// Same public check for either direction of a private loan vote.
    AuthorizeLoanVote {
        approver: AccountId,
    },
}

/// Effects on a member shard.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum MemberEffect {
    Init {
        sacco: AccountId,
        identity: AccountId,
        officer: Option<AccountId>,
    },
    RecordDeposit {
        sacco: AccountId,
        recorder: AccountId,
        amount: u128,
        deposit_type: DepositType,
    },
    AttachLoan {
        sacco: AccountId,
        loan: AccountId,
        signer: AccountId,
        officer: Option<AccountId>,
    },
    CheckLoan {
        sacco: AccountId,
        loan: AccountId,
    },
    AuthorizeIdentity {
        sacco: AccountId,
        signer: AccountId,
    },
}

/// Effects on a deposit shard.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum DepositEffect {
    Init(Deposit),
    Confirm {
        receipt: AccountId,
        member: AccountId,
        sacco: AccountId,
        expected: [u8; 32],
    },
}

/// Effects on a loan shard.
///
/// Every follow-up effect carries the SACCO it belongs to: the shard stores
/// `sacco_id` at Init and compares it on each transition, because the approval
/// check runs in the SACCO shard and cannot see this account.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum LoanEffect {
    Init {
        sacco: AccountId,
        member: AccountId,
        applicant: AccountId,
        officer: Option<AccountId>,
        principal: u128,
        purpose: String,
        required_approvals: u8,
        evidence_bytes: u16,
    },
    Approve {
        sacco: AccountId,
        approver: AccountId,
        loan_id: AccountId,
        expected: [u8; 32],
    },
    Reject {
        sacco: AccountId,
        approver: AccountId,
        loan_id: AccountId,
        expected: [u8; 32],
    },
    Disburse {
        sacco: AccountId,
        member: AccountId,
        evidence_cid: String,
        principal: u128,
    },
    Repay {
        sacco: AccountId,
        member: AccountId,
        amount: u128,
        reference: String,
    },
}

/// Effects on an expense shard. The SACCO id is carried for the same reason as
/// on `LoanEffect`.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum ExpenseEffect {
    Init {
        sacco: AccountId,
        amount: u128,
        purpose: String,
        evidence_cid: String,
        requested_by: AccountId,
        required_approvals: u8,
    },
    Approve {
        sacco: AccountId,
        approver: AccountId,
    },
    Reject {
        sacco: AccountId,
        approver: AccountId,
    },
    Execute {
        sacco: AccountId,
        executed_evidence: String,
        amount: u128,
    },
}

/// Effects on a period-summary shard.
#[derive(Debug, Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum SummaryEffect {
    Init {
        sacco: AccountId,
        label: String,
        totals: Totals,
    },
}
