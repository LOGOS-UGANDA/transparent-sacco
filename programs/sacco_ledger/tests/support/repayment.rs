//! Private repayment fixtures. Receipt tags are synthetic.
use super::{
    deposit::descriptor,
    disbursement::{payment_fixture, payment_roles},
};
use nssa_core::{
    account::Account, execution_state::RootCall, program::AccountMeta, PrivateWitness,
};
use sacco_ledger_core::{codec::encode, transition::register::RepaymentV1, Instruction};

pub fn request(tag: u8, amount: u128) -> RepaymentV1 {
    RepaymentV1 {
        accounts: [
            descriptor(6),
            descriptor(10),
            descriptor(tag),
            descriptor(9),
        ],
        request_id: [tag; 32],
        provider: "MTN".into(),
        destination: "merchant-1".into(),
        reference: format!("IN-{tag}"),
        amount,
        expected: 1,
        history: vec![],
        deposits: vec![],
    }
}

pub fn roles(ctx: &RepaymentV1) -> Vec<AccountMeta> {
    payment_roles(&ctx.accounts)
}

pub fn call(ctx: &RepaymentV1) -> Instruction {
    Instruction::RecordRepayment {
        private_v1: encode(ctx),
    }
}

pub fn fixture(
    ctx: &RepaymentV1,
    member: Account,
    loan: Account,
    register: Account,
) -> (RootCall, Vec<PrivateWitness>) {
    payment_fixture(
        &ctx.accounts,
        roles(ctx),
        call(ctx),
        ctx.request_id[0],
        [member, loan, register],
    )
}
