//! The `sacco_ledger` IDL: one declarative table, rendered to JSON.
//!
//! v0.3 removed SPEL's IDL generation, so the artifact is produced here and
//! compared in CI. Adding an instruction without its entry fails to compile
//! (`variant_name`) and fails the coverage test.

use sacco_ledger_core::Instruction;

/// One account in an instruction's account list.
pub struct AccountSpec {
    pub name: &'static str,
    pub writable: bool,
    pub signer: bool,
    pub init: bool,
}

/// The declared type of an argument: a scalar name, or a fixed set of values.
pub enum ArgType {
    Scalar(&'static str),
    Enum(&'static [&'static str]),
}

/// One argument in an instruction's argument list.
pub struct ArgSpec {
    pub name: &'static str,
    pub ty: ArgType,
}

/// One instruction in the IDL.
pub struct InstructionSpec {
    pub name: &'static str,
    pub accounts: &'static [AccountSpec],
    pub args: &'static [ArgSpec],
}

const NONE: &[ArgSpec] = &[];

/// The account types the program owns, in shard order.
const ACCOUNT_TYPES: &[&str] = &[
    "Sacco",
    "Member",
    "Deposit",
    "Loan",
    "Expense",
    "PeriodSummary",
    "ProgramConfig",
    "DepositRegister",
    "DepositAnchor",
    "Roster",
    "RosterAnchor",
    "PrivateReceipt",
];

/// Structured argument types referenced by name from instruction args.
const TYPE_DEFS: &[(&str, &[(&str, &str)])] = &[(
    "totals",
    &[
        ("deposits_savings", "u128"),
        ("deposits_share_capital", "u128"),
        ("loans_disbursed", "u128"),
        ("loans_repaid", "u128"),
        ("expenses", "u128"),
    ],
)];

/// Notes copied into the artifact for client authors.
const NOTES: &[&str] = &[
    "PublishGroupedTotals is private only. private_v1 encodes grouped::Request with Borsh. Freeze, then settle. Report PDAs are initialized only for released categories. Only the register, preparer and reviewer authorize.",
    "ApplyLoan is private only. private_v1 encodes ApplicationV1 with Borsh. Only the SACCO is public. Omit the final mention only when the member is the registered applicant. Reserve evidence bytes for later disbursement. Append officer: Option<AccountId> matching the enrolled public officer account exactly.",
    "AddMember is private only. private_v1 is Borsh EnrollmentV1. The first registration binds the private roster and checks legacy IDs. Further registrations use the same binding. Append officer: Option<AccountId> verified by the enrolling admin. None attests no officer role. Older unlinked payloads are invalid.",
    "RecordDeposit is private only. private_v1 encodes DepositContextV1 with Borsh. Admin enrollment initializes register and anchor together. Subsequent calls check the anchor without rewriting it.",
    "Attestation model: the program records and approves off-chain money events; it holds no value and no token transfers occur.",
    "ConfirmDeposit is private only. private_v1 encodes ConfirmationV1 with Borsh. All three roles require private authorization. Merge the last two mentions only when the member is the registered identity.",
    "ApproveLoan is private only. private_v1 encodes ApprovalV1 with Borsh. The SACCO and committee signer are public. The authorized loan and review digest are private.",
    "RejectLoan is private only. private_v1 encodes VoteV1 with a rejection digest. The public committee check is identical for approval and rejection.",
    "DisburseLoan is private only. private_v1 encodes DisbursementV1 with Borsh. Only the SACCO, approver and shared register anchor are public. The receipt is pending grouped reporting.",
    "RecordRepayment is private only. private_v1 encodes RepaymentV1 with Borsh. Include the original deposit acceptances and repayment history. After the first repayment, RecordDeposit requires DepositWithRepayments.",
    "Unit variants (verify_sacco, approve_expense and reject_expense) carry no args. Argument names match the Instruction enum fields.",
    "Approval thresholds are pinned into loans and expenses at creation and validated against the live SACCO config, because an effect cannot read another shard.",
    "Initialized accounts require authorization except for the deterministic config and grouped report addresses checked by the program.",
    "In v1 verify_sacco is self-verification by the SACCO admin.",
];

/// Every instruction, in enum order.
pub const INSTRUCTIONS: &[InstructionSpec] = &[
    InstructionSpec {
        name: "initialize",
        accounts: &[AccountSpec {
            name: "config",
            writable: true,
            signer: false,
            init: true,
        }],
        args: NONE,
    },
    InstructionSpec {
        name: "register_sacco",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: true,
                signer: true,
                init: true,
            },
            AccountSpec {
                name: "admin",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[
            ArgSpec {
                name: "name",
                ty: ArgType::Scalar("string"),
            },
            ArgSpec {
                name: "registration_number",
                ty: ArgType::Scalar("string"),
            },
            ArgSpec {
                name: "treasury",
                ty: ArgType::Scalar("account_id"),
            },
        ],
    },
    InstructionSpec {
        name: "verify_sacco",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "admin",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: NONE,
    },
    InstructionSpec {
        name: "add_approver",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "admin",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "approver",
            ty: ArgType::Scalar("account_id"),
        }],
    },
    InstructionSpec {
        name: "add_supervisor",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "admin",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "supervisor",
            ty: ArgType::Scalar("account_id"),
        }],
    },
    InstructionSpec {
        name: "add_member",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "member",
                writable: true,
                signer: true,
                init: true,
            },
            AccountSpec {
                name: "admin",
                writable: false,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "roster",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "anchor",
                writable: true,
                signer: false,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "private_v1",
            ty: ArgType::Scalar("bytes"),
        }],
    },
    InstructionSpec {
        name: "record_deposit",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "member_account",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "deposit",
                writable: true,
                signer: true,
                init: true,
            },
            AccountSpec {
                name: "recorder",
                writable: false,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "register",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "anchor",
                writable: true,
                signer: false,
                init: false,
            },
        ],
        args: &[
            ArgSpec {
                name: "member",
                ty: ArgType::Scalar("account_id"),
            },
            ArgSpec {
                name: "amount",
                ty: ArgType::Scalar("u128"),
            },
            ArgSpec {
                name: "deposit_type",
                ty: ArgType::Enum(&["savings", "share_capital"]),
            },
            ArgSpec {
                name: "reference",
                ty: ArgType::Scalar("string"),
            },
            ArgSpec {
                name: "private_v1",
                ty: ArgType::Scalar("bytes"),
            },
        ],
    },
    InstructionSpec {
        name: "confirm_deposit",
        accounts: &[
            AccountSpec {
                name: "deposit",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "member_account",
                writable: false,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "member_signer",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "private_v1",
            ty: ArgType::Scalar("bytes"),
        }],
    },
    InstructionSpec {
        name: "apply_loan",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "member_account",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "loan",
                writable: true,
                signer: true,
                init: true,
            },
            AccountSpec {
                name: "member_signer",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "private_v1",
            ty: ArgType::Scalar("bytes"),
        }],
    },
    InstructionSpec {
        name: "approve_loan",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "loan",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "approver",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "private_v1",
            ty: ArgType::Scalar("bytes"),
        }],
    },
    InstructionSpec {
        name: "reject_loan",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "loan",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "approver",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "private_v1",
            ty: ArgType::Scalar("bytes"),
        }],
    },
    InstructionSpec {
        name: "disburse_loan",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "member_account",
                writable: false,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "loan",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "approver",
                writable: false,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "receipt",
                writable: true,
                signer: true,
                init: true,
            },
            AccountSpec {
                name: "register",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "anchor",
                writable: true,
                signer: false,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "private_v1",
            ty: ArgType::Scalar("bytes"),
        }],
    },
    InstructionSpec {
        name: "record_repayment",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "member_account",
                writable: false,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "loan_account",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "approver",
                writable: false,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "receipt",
                writable: true,
                signer: true,
                init: true,
            },
            AccountSpec {
                name: "register",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "anchor",
                writable: false,
                signer: false,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "private_v1",
            ty: ArgType::Scalar("bytes"),
        }],
    },
    InstructionSpec {
        name: "propose_expense",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "expense",
                writable: true,
                signer: true,
                init: true,
            },
            AccountSpec {
                name: "proposer",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[
            ArgSpec {
                name: "amount",
                ty: ArgType::Scalar("u128"),
            },
            ArgSpec {
                name: "purpose",
                ty: ArgType::Scalar("string"),
            },
            ArgSpec {
                name: "evidence_cid",
                ty: ArgType::Scalar("string"),
            },
            ArgSpec {
                name: "required_approvals",
                ty: ArgType::Scalar("u8"),
            },
        ],
    },
    InstructionSpec {
        name: "approve_expense",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "expense",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "approver",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: NONE,
    },
    InstructionSpec {
        name: "reject_expense",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "expense",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "approver",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: NONE,
    },
    InstructionSpec {
        name: "execute_expense",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "expense",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "approver",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[
            ArgSpec {
                name: "executed_evidence",
                ty: ArgType::Scalar("string"),
            },
            ArgSpec {
                name: "amount",
                ty: ArgType::Scalar("u128"),
            },
        ],
    },
    InstructionSpec {
        name: "post_period_summary",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "summary",
                writable: true,
                signer: true,
                init: true,
            },
            AccountSpec {
                name: "poster",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[
            ArgSpec {
                name: "label",
                ty: ArgType::Scalar("string"),
            },
            ArgSpec {
                name: "totals",
                ty: ArgType::Scalar("totals"),
            },
        ],
    },
    InstructionSpec {
        name: "set_required_approvals",
        accounts: &[
            AccountSpec {
                name: "sacco",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "admin",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "required_approvals",
            ty: ArgType::Scalar("u8"),
        }],
    },
    InstructionSpec {
        name: "publish_grouped_totals",
        accounts: &[
            AccountSpec {
                name: "register",
                writable: true,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "anchor",
                writable: false,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "sacco",
                writable: true,
                signer: false,
                init: false,
            },
            AccountSpec {
                name: "savings_report",
                writable: true,
                signer: false,
                init: true,
            },
            AccountSpec {
                name: "shares_report",
                writable: true,
                signer: false,
                init: true,
            },
            AccountSpec {
                name: "disbursement_report",
                writable: true,
                signer: false,
                init: true,
            },
            AccountSpec {
                name: "repayment_report",
                writable: true,
                signer: false,
                init: true,
            },
            AccountSpec {
                name: "preparer",
                writable: false,
                signer: true,
                init: false,
            },
            AccountSpec {
                name: "reviewer",
                writable: false,
                signer: true,
                init: false,
            },
        ],
        args: &[ArgSpec {
            name: "private_v1",
            ty: ArgType::Scalar("bytes"),
        }],
    },
];

/// Return the declarative account metadata for an instruction name.
pub fn instruction_spec(name: &str) -> Option<&'static InstructionSpec> {
    INSTRUCTIONS.iter().find(|spec| spec.name == name)
}

/// JSON-safe account order and authorization metadata for native clients.
pub fn instruction_accounts_json(name: &str) -> Option<String> {
    let spec = instruction_spec(name)?;
    let accounts = spec.accounts.iter().map(|account| {
        serde_json::json!({
            "name": account.name,
            "writable": account.writable,
            "signer": account.signer,
            "init": account.init,
        })
    });
    serde_json::to_string(&serde_json::Value::Array(accounts.collect())).ok()
}

/// The IDL name of an instruction. Exhaustive on purpose: a new variant will
/// not compile until it is named here and added to `INSTRUCTIONS`.
#[must_use]
pub fn variant_name(instruction: &Instruction) -> &'static str {
    match instruction {
        Instruction::PublishGroupedTotals { .. } => "publish_grouped_totals",
        Instruction::Initialize => "initialize",
        Instruction::RegisterSacco { .. } => "register_sacco",
        Instruction::VerifySacco => "verify_sacco",
        Instruction::AddApprover { .. } => "add_approver",
        Instruction::SetRequiredApprovals { .. } => "set_required_approvals",
        Instruction::AddSupervisor { .. } => "add_supervisor",
        Instruction::AddMember { .. } => "add_member",
        Instruction::RecordDeposit { .. } => "record_deposit",
        Instruction::ConfirmDeposit { .. } => "confirm_deposit",
        Instruction::ApplyLoan { .. } => "apply_loan",
        Instruction::ApproveLoan { .. } => "approve_loan",
        Instruction::RejectLoan { .. } => "reject_loan",
        Instruction::DisburseLoan { .. } => "disburse_loan",
        Instruction::RecordRepayment { .. } => "record_repayment",
        Instruction::ProposeExpense { .. } => "propose_expense",
        Instruction::ApproveExpense => "approve_expense",
        Instruction::RejectExpense => "reject_expense",
        Instruction::ExecuteExpense { .. } => "execute_expense",
        Instruction::PostPeriodSummary { .. } => "post_period_summary",
    }
}

/// Renders the IDL document exactly as `artifacts/sacco_ledger-idl.json` stores it.
#[must_use]
pub fn render() -> String {
    let instructions: Vec<serde_json::Value> = INSTRUCTIONS
        .iter()
        .map(|spec| {
            serde_json::json!({
                "name": spec.name,
                "accounts": spec.accounts.iter().map(|account| serde_json::json!({
                    "name": account.name,
                    "writable": account.writable,
                    "signer": account.signer,
                    "init": account.init,
                })).collect::<Vec<_>>(),
                "args": spec.args.iter().map(|arg| serde_json::json!({
                    "name": arg.name,
                    "type": match arg.ty {
                        ArgType::Scalar(name) => serde_json::json!(name),
                        ArgType::Enum(values) => serde_json::json!({ "enum": values }),
                    },
                })).collect::<Vec<_>>(),
            })
        })
        .collect();

    let types: serde_json::Map<String, serde_json::Value> = TYPE_DEFS
        .iter()
        .map(|(name, fields)| {
            (
                (*name).to_string(),
                serde_json::json!({
                    "kind": "struct",
                    "fields": fields.iter().map(|(field, ty)| serde_json::json!({
                        "name": field,
                        "type": ty,
                    })).collect::<Vec<_>>(),
                }),
            )
        })
        .collect();

    let document = serde_json::json!({
        "version": "0.3.0",
        "name": "sacco_ledger",
        "description": "Transparent SACCO attestation ledger: deposits, loans and expenses recorded and approved on chain; value stays off chain. Hand-maintained IDL table kept in lockstep with sacco_ledger_core::Instruction (see idl coverage tests).",
        "instructions": instructions,
        "account_types": ACCOUNT_TYPES,
        "types": types,
        "notes": NOTES,
    });

    let mut rendered = serde_json::to_string_pretty(&document).expect("IDL serializes");
    rendered.push('\n');
    rendered
}
