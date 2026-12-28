//! Synthetic transfer and account roles for local tests.
use super::deposit::{aid, descriptor, meta, unsigned, PROGRAM};
use nssa_core::{
    account::{Account, ProgramShardSelector},
    execution_state::RootCall,
    program::AccountMeta,
    AuthorizationSecretKey, EncryptedAccountData, NullifierSecretKey, NullifierWitness,
    PrivateWitness, WitnessKind,
};
use sacco_ledger_core::{
    codec::encode,
    transition::register::{anchor_id, DisbursementV1, PrivateAccount, Transfer},
    Instruction,
};

pub fn request() -> DisbursementV1 {
    DisbursementV1 {
        accounts: [descriptor(6), descriptor(10), descriptor(11), descriptor(9)],
        transfer: Transfer {
            request_id: [11; 32],
            provider: "BANK".into(),
            destination: "recipient-1".into(),
            reference: "OUT-0001".into(),
            principal: 200_000,
        },
        evidence_cid: "bafy-disbursement".into(),
        enroll: true,
        expected: 1,
        history: vec![],
    }
}

pub fn roles(ctx: &DisbursementV1) -> Vec<AccountMeta> {
    payment_roles(&ctx.accounts)
}

pub fn payment_roles(accounts: &[PrivateAccount; 4]) -> Vec<AccountMeta> {
    let [member, loan, receipt, register] = accounts;
    vec![
        unsigned(aid(1)),
        meta(member.id()),
        meta(loan.id()),
        meta(aid(2)),
        meta(receipt.id()),
        meta(register.id()),
        unsigned(anchor_id(PROGRAM, aid(1))),
    ]
}

pub fn call(ctx: &DisbursementV1) -> Instruction {
    Instruction::DisburseLoan {
        private_v1: encode(ctx),
    }
}

pub fn fixture(
    member: Account,
    loan: Account,
    register: Account,
) -> (RootCall, Vec<PrivateWitness>) {
    let mut ctx = request();
    ctx.enroll = false;
    payment_fixture(
        &ctx.accounts,
        roles(&ctx),
        call(&ctx),
        11,
        [member, loan, register],
    )
}

pub fn payment_fixture(
    accounts: &[PrivateAccount; 4],
    roles: Vec<AccountMeta>,
    instruction: Instruction,
    receipt_tag: u8,
    [member, loan, register]: [Account; 3],
) -> (RootCall, Vec<PrivateWitness>) {
    let root = RootCall {
        program_account_id: PROGRAM,
        authorized_accounts: vec![aid(2)],
        shard_selectors: roles
            .into_iter()
            .map(|role| ProgramShardSelector {
                account_id: role.account_id,
                program_account_id: PROGRAM,
            })
            .collect(),
        instruction_data: encode(&instruction),
    };
    let witnesses = accounts
        .iter()
        .zip([
            (6, member),
            (10, loan),
            (receipt_tag, Account::default()),
            (9, register),
        ])
        .map(|(keys, (tag, account))| {
            let ask = AuthorizationSecretKey([tag; 32]);
            let nullifier = if tag == receipt_tag {
                NullifierWitness::Init {
                    npk: keys.nullifier,
                    commitment_root: [8; 32],
                }
            } else {
                NullifierWitness::Update {
                    account,
                    nsk: NullifierSecretKey::from(&ask),
                    view_tag: EncryptedAccountData::compute_view_tag(
                        &keys.nullifier,
                        &keys.viewing,
                    ),
                    membership_proof: (0, vec![]),
                }
            };
            PrivateWitness {
                vpk: keys.viewing.clone(),
                identifier: keys.identifier,
                random_seed: [tag + 100 + 2 * receipt_tag; 32],
                kind: WitnessKind::Regular { ask: Some(ask) },
                nullifier,
            }
        })
        .collect();
    (root, witnesses)
}
