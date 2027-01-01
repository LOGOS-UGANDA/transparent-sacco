//! Instruction planning: assert what metadata can prove, then name one effect per shard.

use nssa_core::program::{AccountMeta, Plan, PlanInput};
use sacco_ledger_core::effect::{
    ConfigEffect, DepositEffect, Effect, ExpenseEffect, LoanEffect, MemberEffect, SaccoEffect,
    SummaryEffect,
};
use sacco_ledger_core::{compute_config_pda, Deposit, Instruction};

/// The registry layout version this build writes and expects.
pub const CONFIG_VERSION: u8 = 1;

/// Reads an account's signer flag, panicking with the instruction's own rule text.
#[must_use]
pub fn signer(account: &AccountMeta, rule: &str) -> nssa_core::account::AccountId {
    assert!(account.is_authorized, "{rule}");
    account.account_id
}

/// Builds the effect plan for one instruction.
pub fn plan(input: &PlanInput, instruction: Instruction) -> Plan {
    let mut plan = Plan::new(input);
    match instruction {
        Instruction::PublishGroupedTotals { private_v1 } => {
            crate::reporting::plan(input, &mut plan, &private_v1);
        }
        Instruction::Initialize => {
            let [config] = <&[_; 1]>::try_from(input.accounts.as_slice())
                .expect("Initialize requires exactly 1 account");
            assert_eq!(
                config.account_id,
                compute_config_pda(input.self_account_id),
                "Config account must match the program-derived address"
            );
            plan.effect(
                config,
                &Effect::Config(ConfigEffect::Init {
                    version: CONFIG_VERSION,
                }),
            );
        }
        Instruction::RegisterSacco {
            name,
            registration_number,
            treasury,
        } => {
            let [sacco, admin] = <&[_; 2]>::try_from(input.accounts.as_slice())
                .expect("RegisterSacco requires sacco and admin");
            assert!(sacco.is_authorized, "Sacco account must be authorized");
            let admin = signer(admin, "Admin must authorize registration");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::Register {
                    name,
                    registration_number,
                    treasury,
                    admin,
                }),
            );
        }
        Instruction::VerifySacco => {
            let [sacco, admin] = <&[_; 2]>::try_from(input.accounts.as_slice())
                .expect("VerifySacco requires sacco and admin");
            let admin = signer(admin, "Admin must authorize verification");
            plan.effect(sacco, &Effect::Sacco(SaccoEffect::Verify { admin }));
        }
        Instruction::AddApprover { approver } => {
            let [sacco, admin] = <&[_; 2]>::try_from(input.accounts.as_slice())
                .expect("AddApprover requires sacco and admin");
            let admin = signer(admin, "Admin must authorize");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::AddApprover { admin, approver }),
            );
        }
        Instruction::SetRequiredApprovals { required_approvals } => {
            let [sacco, admin] = <&[_; 2]>::try_from(input.accounts.as_slice())
                .expect("SetRequiredApprovals requires sacco and admin");
            let admin = signer(admin, "Admin must authorize");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::SetRequiredApprovals {
                    admin,
                    required_approvals,
                }),
            );
        }
        Instruction::AddSupervisor { supervisor } => {
            let [sacco, admin] = <&[_; 2]>::try_from(input.accounts.as_slice())
                .expect("AddSupervisor requires sacco and admin");
            let admin = signer(admin, "Admin must authorize");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::AddSupervisor { admin, supervisor }),
            );
        }
        Instruction::AddMember { private_v1 } => {
            use sacco_ledger_core::transition::roster;
            let [sacco, member, admin, list, anchor] =
                <&[_; 5]>::try_from(input.accounts.as_slice())
                    .expect("AddMember requires SACCO, member, admin, roster and anchor");
            assert!(
                input.caller_account_id.is_none(),
                "Direct enrollment required"
            );
            for (index, role) in input.accounts.iter().enumerate() {
                assert_eq!(
                    role.program_account_id, input.self_account_id,
                    "Foreign membership shard"
                );
                assert!(
                    !input.accounts[..index]
                        .iter()
                        .any(|m| m.account_id == role.account_id),
                    "Duplicate membership role"
                );
            }
            let ctx: roster::EnrollmentV1 =
                sacco_ledger_core::codec::decode(&private_v1).expect("Invalid private enrollment");
            let sacco_id = sacco.account_id;
            let admin = signer(admin, "Admin must authorize");
            assert!(
                signer(member, "Missing private member authorization") == ctx.member.id(),
                "Private member mismatch"
            );
            assert!(
                signer(list, "Missing private roster authorization") == ctx.roster.id(),
                "Private roster mismatch"
            );
            assert_eq!(
                anchor.account_id,
                roster::anchor_id(input.self_account_id, sacco_id),
                "Wrong roster anchor"
            );
            assert!(
                ctx.previous.len() < sacco_ledger_core::MAX_SACCO_MEMBERS,
                "Member limit reached"
            );
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::AddMember {
                    admin,
                    legacy: ctx.initialize.then(|| roster::history(&ctx.previous)),
                }),
            );
            plan.effect(
                anchor,
                &Effect::RosterAnchor {
                    binding: roster::commitment(sacco_id, list.account_id),
                    initialize: ctx.initialize,
                },
            );
            plan.effect(
                member,
                &Effect::Member(MemberEffect::Init {
                    sacco: sacco_id,
                    identity: ctx.identity,
                    officer: ctx.officer,
                }),
            );
            plan.effect(
                list,
                &Effect::Roster {
                    sacco: sacco_id,
                    identity: ctx.identity,
                    previous: ctx.previous,
                    initialize: ctx.initialize,
                },
            );
        }
        Instruction::RecordDeposit {
            member,
            amount,
            deposit_type,
            reference,
            private_v1,
        } => {
            use sacco_ledger_core::transition::register::{
                anchor_id, commitment, DepositContextV1, DepositWithRepayments, Entry, Request,
            };
            let [sacco, member_account, deposit, recorder, register, anchor] =
                <&[_; 6]>::try_from(input.accounts.as_slice())
                    .expect("RecordDeposit requires six accounts");
            assert!(
                input.caller_account_id.is_none(),
                "Direct deposit call required"
            );
            for (index, role) in input.accounts.iter().enumerate() {
                assert_eq!(
                    role.program_account_id, input.self_account_id,
                    "Foreign deposit shard"
                );
                assert!(
                    !input.accounts[..index]
                        .iter()
                        .any(|other| other.account_id == role.account_id),
                    "Duplicate deposit role"
                );
            }
            // Keep existing deposit requests valid until a repayment exists.
            // The register verifies the supplied history, including an empty one.
            let DepositWithRepayments {
                deposit: context,
                repayments,
            } = sacco_ledger_core::codec::decode(&private_v1).unwrap_or_else(|_| {
                DepositWithRepayments {
                    deposit: sacco_ledger_core::codec::decode::<DepositContextV1>(&private_v1)
                        .expect("Invalid private deposit context"),
                    repayments: vec![],
                }
            });
            let sacco_id = sacco.account_id;
            assert_eq!(
                anchor.account_id,
                anchor_id(input.self_account_id, sacco_id),
                "Wrong register anchor"
            );
            assert_eq!(member_account.account_id, member, "Wrong deposit member");
            for (role, keys) in [member_account, deposit, register]
                .into_iter()
                .zip(&context.accounts)
            {
                assert_eq!(
                    signer(role, "Missing private authorization"),
                    keys.id(),
                    "Private account mismatch"
                );
            }
            let recorder = signer(recorder, "Recorder must authorize");
            assert!(amount > 0, "Deposit amount must be greater than 0");
            assert!(
                !reference.trim().is_empty(),
                "Deposit reference must not be empty"
            );
            let enroll = context.enroll;
            let entry = Entry {
                request: Request {
                    id: context.request_id,
                    provider: context.provider,
                    destination: context.destination,
                    receipt: deposit.account_id,
                    payment: Deposit {
                        sacco_id,
                        member_id: member,
                        amount,
                        deposit_type,
                        reference,
                        recorded_by: recorder,
                        confirmed_by_member: false,
                    },
                },
                category_number: context.expected,
            };
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::RecordDeposit { recorder, enroll }),
            );
            plan.effect(
                anchor,
                &Effect::DepositAnchor {
                    binding: commitment(sacco_id, register.account_id),
                    enroll,
                },
            );
            plan.effect(
                member_account,
                &Effect::Member(MemberEffect::RecordDeposit {
                    sacco: sacco_id,
                    recorder,
                    amount,
                    deposit_type,
                }),
            );
            plan.effect(deposit, &Effect::PrivateReceipt(Box::new(entry.clone())));
            plan.effect(
                register,
                &Effect::DepositRegister {
                    entry: Box::new(entry),
                    history: context.history,
                    repayments,
                    enroll,
                },
            );
        }
        Instruction::ConfirmDeposit { private_v1 } => {
            use sacco_ledger_core::transition::deposit::ConfirmationV1;
            assert!(
                input.caller_account_id.is_none(),
                "Direct confirmation required"
            );
            let ctx: ConfirmationV1 = sacco_ledger_core::codec::decode(&private_v1)
                .expect("Invalid private confirmation");
            let [receipt, member, identity] = ctx.accounts.map(|keys| keys.id());
            let count = if member == identity { 2 } else { 3 };
            assert_eq!(
                input.accounts.len(),
                count,
                "Wrong confirmation account count"
            );
            assert!(
                receipt != member && receipt != identity,
                "Duplicate confirmation role"
            );
            for (role, expected) in input.accounts.iter().zip([receipt, member, identity]) {
                assert!(
                    role.program_account_id == input.self_account_id,
                    "Foreign confirmation shard"
                );
                assert!(
                    signer(role, "Missing private confirmation authorization") == expected,
                    "Wrong private confirmation account"
                );
            }
            plan.effect(
                &input.accounts[1],
                &Effect::Member(MemberEffect::AuthorizeIdentity {
                    signer: identity,
                    sacco: ctx.sacco,
                }),
            );
            plan.effect(
                &input.accounts[0],
                &Effect::Deposit(DepositEffect::Confirm {
                    receipt,
                    member,
                    sacco: ctx.sacco,
                    expected: ctx.expected,
                }),
            );
        }
        Instruction::ApplyLoan { private_v1 } => {
            use sacco_ledger_core::transition::loan::ApplicationV1;
            assert!(
                input.caller_account_id.is_none(),
                "Direct loan application required"
            );
            let ctx: ApplicationV1 = sacco_ledger_core::codec::decode(&private_v1)
                .expect("Invalid private loan application");
            let (member_id, loan_id, applicant) =
                (ctx.member.id(), ctx.loan.id(), ctx.applicant.id());
            let count = if member_id == applicant { 3 } else { 4 };
            assert_eq!(
                input.accounts.len(),
                count,
                "Wrong application account count"
            );
            let sacco = &input.accounts[0];
            assert!(
                ![member_id, loan_id, applicant].contains(&sacco.account_id)
                    && loan_id != member_id
                    && loan_id != applicant,
                "Duplicate application role"
            );
            assert!(
                input
                    .accounts
                    .iter()
                    .all(|role| role.program_account_id == input.self_account_id),
                "Foreign loan application shard"
            );
            for (role, expected) in input.accounts[1..]
                .iter()
                .zip([member_id, loan_id, applicant])
            {
                assert!(
                    signer(role, "Missing private loan authorization") == expected,
                    "Wrong private loan account"
                );
            }
            let required_approvals = ctx.required_approvals;
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::AuthorizeProposal { required_approvals }),
            );
            plan.effect(
                &input.accounts[1],
                &Effect::Member(MemberEffect::AttachLoan {
                    sacco: sacco.account_id,
                    loan: loan_id,
                    signer: applicant,
                    officer: ctx.officer,
                }),
            );
            plan.effect(
                &input.accounts[2],
                &Effect::Loan(LoanEffect::Init {
                    sacco: sacco.account_id,
                    member: member_id,
                    applicant,
                    officer: ctx.officer,
                    principal: ctx.amount,
                    purpose: ctx.purpose,
                    required_approvals,
                    evidence_bytes: ctx.evidence_bytes,
                }),
            );
        }
        Instruction::ApproveLoan { ref private_v1 }
        | Instruction::RejectLoan { ref private_v1 } => {
            use sacco_ledger_core::transition::loan::VoteV1;
            assert!(
                input.caller_account_id.is_none(),
                "Direct loan vote required"
            );
            let [sacco, loan, voter] = <&[_; 3]>::try_from(input.accounts.as_slice())
                .expect("Loan vote requires SACCO, private loan and approver");
            assert!(
                input
                    .accounts
                    .iter()
                    .all(|a| a.program_account_id == input.self_account_id),
                "Foreign vote shard"
            );
            let ctx: VoteV1 =
                sacco_ledger_core::codec::decode(private_v1).expect("Invalid private loan vote");
            let approver = signer(voter, "Approver must authorize");
            let loan_id = signer(loan, "Missing private loan authorization");
            assert!(loan_id == ctx.loan.id(), "Wrong private loan");
            assert!(
                loan_id != approver && loan_id != sacco.account_id && approver != sacco.account_id,
                "Duplicate vote role"
            );
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::AuthorizeLoanVote { approver }),
            );
            let vote = if matches!(instruction, Instruction::RejectLoan { .. }) {
                LoanEffect::Reject {
                    sacco: sacco.account_id,
                    approver,
                    loan_id,
                    expected: ctx.expected,
                }
            } else {
                LoanEffect::Approve {
                    sacco: sacco.account_id,
                    approver,
                    loan_id,
                    expected: ctx.expected,
                }
            };
            plan.effect(loan, &Effect::Loan(vote));
        }
        Instruction::DisburseLoan { private_v1 } => {
            use sacco_ledger_core::transition::register::{
                commitment, DisbursementEntry, DisbursementV1,
            };
            let ctx: DisbursementV1 = sacco_ledger_core::codec::decode(&private_v1)
                .expect("Invalid private disbursement");
            let [sacco, member, loan, recorder, receipt, register, anchor] =
                loan_payment_roles(input, &ctx.accounts);
            let sacco_id = sacco.account_id;
            let approver = signer(recorder, "Approver must authorize");
            let enroll = ctx.enroll;
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::DisburseLoan { approver, enroll }),
            );
            plan.effect(
                anchor,
                &Effect::DepositAnchor {
                    binding: commitment(sacco_id, register.account_id),
                    enroll,
                },
            );
            plan.effect(
                loan,
                &Effect::Loan(LoanEffect::Disburse {
                    sacco: sacco_id,
                    member: member.account_id,
                    evidence_cid: ctx.evidence_cid,
                    principal: ctx.transfer.principal,
                }),
            );
            plan.effect(
                member,
                &Effect::Member(MemberEffect::CheckLoan {
                    sacco: sacco_id,
                    loan: loan.account_id,
                }),
            );
            let entry = Box::new(DisbursementEntry {
                sacco: sacco_id,
                member: member.account_id,
                loan: loan.account_id,
                receipt: receipt.account_id,
                recorder: approver,
                transfer: ctx.transfer,
                category_number: ctx.expected,
            });
            plan.effect(receipt, &Effect::DisbursementReceipt(entry.clone()));
            plan.effect(
                register,
                &Effect::DisbursementRegister {
                    entry,
                    history: ctx.history,
                    enroll,
                },
            );
        }
        Instruction::RecordRepayment { private_v1 } => {
            use sacco_ledger_core::transition::register::{
                commitment, RepaymentEntry, RepaymentV1,
            };
            let ctx: RepaymentV1 =
                sacco_ledger_core::codec::decode(&private_v1).expect("Invalid private repayment");
            let [sacco, member, loan, recorder, receipt, register, anchor] =
                loan_payment_roles(input, &ctx.accounts);
            let sacco_id = sacco.account_id;
            let approver = signer(recorder, "Approver must authorize");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::RecordRepayment { approver }),
            );
            plan.effect(
                loan,
                &Effect::Loan(LoanEffect::Repay {
                    sacco: sacco_id,
                    member: member.account_id,
                    amount: ctx.amount,
                    reference: ctx.reference.clone(),
                }),
            );
            plan.effect(
                member,
                &Effect::Member(MemberEffect::CheckLoan {
                    sacco: sacco_id,
                    loan: loan.account_id,
                }),
            );
            plan.effect(
                anchor,
                &Effect::DepositAnchor {
                    binding: commitment(sacco_id, register.account_id),
                    enroll: false,
                },
            );
            let entry = Box::new(RepaymentEntry {
                sacco: sacco_id,
                member: member.account_id,
                loan: loan.account_id,
                receipt: receipt.account_id,
                recorder: approver,
                category_number: ctx.expected,
                request_id: ctx.request_id,
                provider: ctx.provider,
                destination: ctx.destination,
                reference: ctx.reference,
                amount: ctx.amount,
            });
            plan.effect(receipt, &Effect::RepaymentReceipt(entry.clone()));
            plan.effect(
                register,
                &Effect::RepaymentRegister {
                    entry,
                    history: ctx.history,
                    deposits: ctx.deposits,
                },
            );
        }
        Instruction::ProposeExpense {
            amount,
            purpose,
            evidence_cid,
            required_approvals,
        } => {
            let [sacco, expense, proposer] = <&[_; 3]>::try_from(input.accounts.as_slice())
                .expect("ProposeExpense requires sacco, expense and proposer");
            assert!(expense.is_authorized, "Expense account must be authorized");
            let proposer = signer(proposer, "Proposer must authorize");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::ProposeExpense {
                    proposer,
                    amount,
                    required_approvals,
                }),
            );
            plan.effect(
                expense,
                &Effect::Expense(ExpenseEffect::Init {
                    sacco: sacco.account_id,
                    amount,
                    purpose,
                    evidence_cid,
                    requested_by: proposer,
                    required_approvals,
                }),
            );
        }
        Instruction::ApproveExpense => {
            let [sacco, expense, approver] = <&[_; 3]>::try_from(input.accounts.as_slice())
                .expect("ApproveExpense requires sacco, expense and approver");
            let approver = signer(approver, "Approver must authorize");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::AuthorizeApprover { approver }),
            );
            plan.effect(
                expense,
                &Effect::Expense(ExpenseEffect::Approve {
                    sacco: sacco.account_id,
                    approver,
                }),
            );
        }
        Instruction::RejectExpense => {
            let [sacco, expense, approver] = <&[_; 3]>::try_from(input.accounts.as_slice())
                .expect("RejectExpense requires sacco, expense and approver");
            let approver = signer(approver, "Approver must authorize");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::AuthorizeApprover { approver }),
            );
            plan.effect(
                expense,
                &Effect::Expense(ExpenseEffect::Reject {
                    sacco: sacco.account_id,
                    approver,
                }),
            );
        }
        Instruction::ExecuteExpense {
            executed_evidence,
            amount,
        } => {
            // Attestation model: expense totals are not capped by deposits;
            // execution records the off-chain payment reference only.
            let [sacco, expense, approver] = <&[_; 3]>::try_from(input.accounts.as_slice())
                .expect("ExecuteExpense requires sacco, expense and approver");
            let approver = signer(approver, "Approver must authorize");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::ExecuteExpense { approver, amount }),
            );
            plan.effect(
                expense,
                &Effect::Expense(ExpenseEffect::Execute {
                    sacco: sacco.account_id,
                    executed_evidence,
                    amount,
                }),
            );
        }
        Instruction::PostPeriodSummary { label, totals } => {
            let [sacco, summary, poster] = <&[_; 3]>::try_from(input.accounts.as_slice())
                .expect("PostPeriodSummary requires sacco, summary and poster");
            assert!(summary.is_authorized, "Summary account must be authorized");
            let poster = signer(poster, "Poster must authorize");
            plan.effect(
                sacco,
                &Effect::Sacco(SaccoEffect::HoldTotals {
                    label: label.clone(),
                    totals,
                    poster,
                }),
            );
            plan.effect(
                summary,
                &Effect::Summary(SummaryEffect::Init {
                    sacco: sacco.account_id,
                    label,
                    totals,
                }),
            );
        }
    }
    let mut effected_accounts = Vec::new();
    for effect in &plan.output().effects {
        assert!(
            !effected_accounts.contains(&effect.selector.account_id),
            "Instruction cannot apply multiple effects to the same account"
        );
        effected_accounts.push(effect.selector.account_id);
    }
    plan
}

/// Both payment directions require the same four private authorizations.
fn loan_payment_roles<'a>(
    input: &'a PlanInput,
    keys_by_role: &[sacco_ledger_core::transition::register::PrivateAccount; 4],
) -> &'a [AccountMeta; 7] {
    use sacco_ledger_core::transition::register::anchor_id;
    assert!(
        input.caller_account_id.is_none(),
        "Direct loan payment required"
    );
    let roles @ [sacco, member, loan, _, receipt, register, anchor] =
        <&[_; 7]>::try_from(input.accounts.as_slice())
            .expect("Loan payment requires seven accounts");
    for (index, role) in input.accounts.iter().enumerate() {
        assert!(
            role.program_account_id == input.self_account_id,
            "Foreign loan payment shard"
        );
        assert!(
            !input.accounts[..index]
                .iter()
                .any(|prior| prior.account_id == role.account_id),
            "Duplicate loan payment role"
        );
    }
    let sacco_id = sacco.account_id;
    assert!(
        anchor.account_id == anchor_id(input.self_account_id, sacco_id),
        "Wrong register anchor"
    );
    for (role, keys) in [member, loan, receipt, register]
        .into_iter()
        .zip(keys_by_role)
    {
        assert!(
            signer(role, "Missing private authorization") == keys.id(),
            "Private account mismatch"
        );
    }
    roles
}
