use lee::program::Program;

pub mod auditor;
#[cfg(target_os = "linux")]
pub mod private_bridge;
pub mod savings_signatures;

pub fn initialize_instruction_data(
) -> Result<nssa_core::program::InstructionData, lee::error::LeeError> {
    Program::serialize_instruction(sacco_ledger_core::Instruction::Initialize)
}

pub fn instruction_data_from_json(
    json: &str,
) -> anyhow::Result<nssa_core::program::InstructionData> {
    // Reject private operations before parsing legacy or versioned fields.
    let value: serde_json::Value = serde_json::from_str(json)?;
    if value.get("PublishGroupedTotals").is_some() || value.as_str() == Some("PublishGroupedTotals")
    {
        anyhow::bail!("Grouped reporting requires a private transaction");
    }
    if value.get("ApproveLoan").is_some() || value.as_str() == Some("ApproveLoan") {
        anyhow::bail!("Loan approvals cannot be submitted publicly");
    }
    if value.get("RejectLoan").is_some() || value.as_str() == Some("RejectLoan") {
        anyhow::bail!("Loan rejections cannot be submitted publicly");
    }
    if value.get("DisburseLoan").is_some() || value.as_str() == Some("DisburseLoan") {
        anyhow::bail!("Loan disbursements cannot be submitted publicly");
    }
    if value.get("RecordRepayment").is_some() || value.as_str() == Some("RecordRepayment") {
        anyhow::bail!("Loan repayments cannot be submitted publicly");
    }
    if value.get("ApplyLoan").is_some() || value.as_str() == Some("ApplyLoan") {
        anyhow::bail!("Loan applications cannot be submitted publicly");
    }
    if value.get("ConfirmDeposit").is_some() || value.as_str() == Some("ConfirmDeposit") {
        anyhow::bail!("Deposit confirmation cannot be submitted publicly");
    }
    if value.get("AddMember").is_some() {
        anyhow::bail!("Membership cannot be submitted publicly");
    }
    if value.get("RecordDeposit").is_some() {
        anyhow::bail!("Deposits cannot be submitted publicly");
    }
    let instruction: sacco_ledger_core::Instruction = serde_json::from_str(json)?;
    if matches!(
        instruction,
        sacco_ledger_core::Instruction::AddMember { .. }
    ) {
        anyhow::bail!("Membership cannot be submitted publicly");
    }
    if matches!(
        instruction,
        sacco_ledger_core::Instruction::RecordDeposit { .. }
    ) {
        anyhow::bail!("Deposits cannot be submitted publicly");
    }
    if matches!(
        instruction,
        sacco_ledger_core::Instruction::ConfirmDeposit { .. }
    ) {
        anyhow::bail!("Deposit confirmation cannot be submitted publicly");
    }
    if matches!(
        instruction,
        sacco_ledger_core::Instruction::ApplyLoan { .. }
    ) {
        anyhow::bail!("Loan applications cannot be submitted publicly");
    }
    if matches!(
        instruction,
        sacco_ledger_core::Instruction::ApproveLoan { .. }
    ) {
        anyhow::bail!("Loan approvals cannot be submitted publicly");
    }
    if matches!(
        instruction,
        sacco_ledger_core::Instruction::RejectLoan { .. }
    ) {
        anyhow::bail!("Loan rejections cannot be submitted publicly");
    }
    if matches!(
        instruction,
        sacco_ledger_core::Instruction::DisburseLoan { .. }
    ) {
        anyhow::bail!("Loan disbursements cannot be submitted publicly");
    }
    if matches!(
        instruction,
        sacco_ledger_core::Instruction::RecordRepayment { .. }
    ) {
        anyhow::bail!("Loan repayments cannot be submitted publicly");
    }
    Ok(Program::serialize_instruction(instruction)?)
}

#[cfg(test)]
mod tests {
    use super::{initialize_instruction_data, instruction_data_from_json};

    #[test]
    fn public_client_rejects_private_reporting() {
        for value in [
            r#""PublishGroupedTotals""#,
            r#"{"PublishGroupedTotals":{"private_v1":[1,2,3]}}"#,
        ] {
            assert!(serde_json::from_str::<sacco_ledger_core::Instruction>(value).is_err());
            assert!(instruction_data_from_json(value).is_err());
        }
    }

    #[test]
    fn initialize_instruction_uses_the_first_borsh_enum_variant() {
        assert_eq!(
            initialize_instruction_data().map(|data| data.to_vec()).ok(),
            Some(vec![0]),
        );
    }

    #[test]
    fn public_client_rejects_approvals_before_wallet_submission() {
        for value in [
            r#""ApproveLoan""#,
            r#"{"ApproveLoan":{}}"#,
            r#"{"ApproveLoan":{"private_v1":[7,8]}}"#,
        ] {
            let error = instruction_data_from_json(value).expect_err("private approval");
            assert_eq!(
                error.to_string(),
                "Loan approvals cannot be submitted publicly"
            );
        }
    }

    #[test]
    fn public_client_rejects_rejections_before_wallet_submission() {
        for value in [
            r#""RejectLoan""#,
            r#"{"RejectLoan":{}}"#,
            r#"{"RejectLoan":{"private_v1":[7,8]}}"#,
        ] {
            let error = instruction_data_from_json(value).expect_err("private rejection");
            assert_eq!(
                error.to_string(),
                "Loan rejections cannot be submitted publicly"
            );
        }
    }

    #[test]
    fn public_client_rejects_disbursements_before_wallet_submission() {
        for value in [
            r#""DisburseLoan""#,
            r#"{"DisburseLoan":{"principal":200000,"evidence_cid":"private"}}"#,
            r#"{"DisburseLoan":{"private_v1":[7,8]}}"#,
        ] {
            let error = instruction_data_from_json(value).expect_err("private disbursement");
            assert_eq!(
                error.to_string(),
                "Loan disbursements cannot be submitted publicly"
            );
        }
    }

    #[test]
    fn public_client_rejects_repayments_before_wallet_submission() {
        for value in [
            r#""RecordRepayment""#,
            r#"{"RecordRepayment":{"loan":"private","amount":50000,"reference":"secret"}}"#,
            r#"{"RecordRepayment":{"private_v1":[7,8]}}"#,
        ] {
            let error = instruction_data_from_json(value).expect_err("private repayment");
            assert_eq!(
                error.to_string(),
                "Loan repayments cannot be submitted publicly"
            );
        }
    }

    #[test]
    fn public_client_rejects_applications_before_wallet_submission() {
        for value in [
            r#""ApplyLoan""#,
            r#"{"ApplyLoan":{"amount":200000,"purpose":"private","required_approvals":2}}"#,
            r#"{"ApplyLoan":{"private_v1":[7,8]}}"#,
        ] {
            let error = instruction_data_from_json(value).expect_err("private application");
            assert_eq!(
                error.to_string(),
                "Loan applications cannot be submitted publicly"
            );
        }
    }

    #[test]
    fn public_client_rejects_confirmations_before_wallet_submission() {
        for value in [
            r#""ConfirmDeposit""#,
            r#"{"ConfirmDeposit":{}}"#,
            r#"{"ConfirmDeposit":{"private_v1":[1,2]}}"#,
        ] {
            let error = instruction_data_from_json(value).expect_err("private confirmation");
            assert_eq!(
                error.to_string(),
                "Deposit confirmation cannot be submitted publicly"
            );
        }
    }

    #[test]
    fn public_client_rejects_membership_before_wallet_submission() {
        for value in [
            r#"{"AddMember":{"identity":"secret"}}"#,
            r#"{"AddMember":{"private_v1":[1,2]}}"#,
        ] {
            let error = instruction_data_from_json(value).expect_err("private membership");
            assert_eq!(error.to_string(), "Membership cannot be submitted publicly");
        }
    }

    #[test]
    fn public_client_rejects_deposits_before_wallet_submission() {
        let json = r#"{"RecordDeposit":{"member":"11111111111111111111111111111111","amount":100,"deposit_type":"Savings","reference":"DEMO-1"}}"#;
        let error = instruction_data_from_json(json).expect_err("public deposits are disabled");
        assert_eq!(error.to_string(), "Deposits cannot be submitted publicly");
    }

    #[test]
    fn idl_shaped_expense_json_serializes_to_propose_expense() {
        let json = r#"{"ProposeExpense":{"amount":100,"purpose":"supplies","evidence_cid":"cid:test","required_approvals":2}}"#;
        assert_eq!(
            instruction_data_from_json(json)
                .map(|data| data.to_vec())
                .ok()
                .and_then(|data| data.first().copied()),
            Some(13)
        );
    }
}
