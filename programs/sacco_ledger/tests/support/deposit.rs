//! Shared synthetic inputs for ledger tests and the guest proof experiment.
use nssa_core::{
    account::{Account, AccountId, ProgramShardSelector},
    execution_state::RootCall,
    program::AccountMeta,
    AuthorizationSecretKey, NullifierPublicKey, NullifierSecretKey, NullifierWitness,
    PrivateWitness, WitnessKind,
};
use sacco_ledger_core::{codec::encode, Instruction, Member};
/// The program's own account id in every test.
pub const PROGRAM: AccountId = AccountId::new([0xAA; 32]);
/// An account id derived from a single byte, e.g. `aid(6)` is the member.
#[must_use]
pub fn aid(n: u8) -> AccountId {
    AccountId::new([n; 32])
}

/// A writable, authorized, program-owned account handle.
#[must_use]
pub fn meta(id: AccountId) -> AccountMeta {
    AccountMeta::new(id, true, PROGRAM)
}

pub fn unsigned(id: AccountId) -> AccountMeta {
    AccountMeta::new(id, false, PROGRAM)
}
/// Synthetic key descriptors for the in-memory ledger. No wallet keys are used.
pub fn descriptor(n: u8) -> sacco_ledger_core::transition::register::PrivateAccount {
    use nssa_core::{encryption::ViewingPublicKey, Identifier, NullifierPublicKey};
    sacco_ledger_core::transition::register::PrivateAccount {
        nullifier: NullifierPublicKey::from(&NullifierSecretKey::from(&AuthorizationSecretKey(
            [n; 32],
        ))),
        viewing: ViewingPublicKey::from_seed(&[n; 32], &[1; 32]),
        identifier: Identifier::new([n; 32]),
    }
}

pub fn context(receipt: u8) -> sacco_ledger_core::transition::register::DepositContextV1 {
    sacco_ledger_core::transition::register::DepositContextV1 {
        accounts: [descriptor(6), descriptor(receipt), descriptor(9)],
        enroll: true,
        request_id: [receipt; 32],
        provider: "MTN".into(),
        destination: "merchant-1".into(),
        expected: 1,
        history: vec![],
    }
}

pub fn roles(ctx: &sacco_ledger_core::transition::register::DepositContextV1) -> [AccountMeta; 6] {
    use sacco_ledger_core::transition::register::anchor_id;
    [
        unsigned(aid(1)),
        meta(ctx.accounts[0].id()),
        meta(ctx.accounts[1].id()),
        meta(aid(2)),
        meta(ctx.accounts[2].id()),
        unsigned(anchor_id(PROGRAM, aid(1))),
    ]
}

pub fn instruction(ctx: &sacco_ledger_core::transition::register::DepositContextV1) -> Instruction {
    Instruction::RecordDeposit {
        member: ctx.accounts[0].id(),
        amount: 100_000,
        deposit_type: sacco_ledger_core::DepositType::Savings,
        reference: "MPZA-1001".into(),
        private_v1: encode(ctx),
    }
}

pub fn fixture() -> (RootCall, Vec<PrivateWitness>) {
    let mut ctx = context(7);
    let member = Member {
        sacco_id: aid(1),
        identity: descriptor(16).id(),
        savings_balance: 0,
        share_capital_balance: 0,
        loan_ids: vec![],
        officer: None,
    };
    let witnesses = ctx
        .accounts
        .iter_mut()
        .zip([6, 7, 9])
        .map(|(keys, n)| {
            let ask = AuthorizationSecretKey([n; 32]);
            let nsk = NullifierSecretKey::from(&ask);
            keys.nullifier = NullifierPublicKey::from(&nsk);
            let nullifier = if n == 6 {
                NullifierWitness::Update {
                    account: Account::default()
                        .with_shard(PROGRAM, encode(&member).try_into().expect("member shard")),
                    nsk,
                    view_tag: nssa_core::EncryptedAccountData::compute_view_tag(
                        &keys.nullifier,
                        &keys.viewing,
                    ),
                    membership_proof: (0, vec![]),
                }
            } else {
                NullifierWitness::Init {
                    npk: keys.nullifier,
                    commitment_root: [8; 32],
                }
            };
            PrivateWitness {
                vpk: keys.viewing.clone(),
                identifier: keys.identifier,
                random_seed: [n; 32],
                kind: WitnessKind::Regular { ask: Some(ask) },
                nullifier,
            }
        })
        .collect();
    let root = RootCall {
        program_account_id: PROGRAM,
        shard_selectors: roles(&ctx)
            .map(|meta| ProgramShardSelector {
                account_id: meta.account_id,
                program_account_id: PROGRAM,
            })
            .to_vec(),
        instruction_data: encode(&instruction(&ctx)),
        authorized_accounts: vec![aid(2)],
    };
    (root, witnesses)
}

pub fn confirmation(expected: [u8; 32]) -> sacco_ledger_core::transition::deposit::ConfirmationV1 {
    sacco_ledger_core::transition::deposit::ConfirmationV1 {
        accounts: [descriptor(7), descriptor(6), descriptor(16)],
        sacco: aid(1),
        expected,
    }
}

pub fn confirm_call(ctx: &sacco_ledger_core::transition::deposit::ConfirmationV1) -> Instruction {
    Instruction::ConfirmDeposit {
        private_v1: encode(ctx),
    }
}

pub fn confirm_roles(
    ctx: &sacco_ledger_core::transition::deposit::ConfirmationV1,
) -> Vec<AccountMeta> {
    let mut roles: Vec<_> = ctx.accounts.iter().map(|k| meta(k.id())).collect();
    if roles[1].account_id == roles[2].account_id {
        roles.pop();
    }
    roles
}

pub fn confirmation_fixture(receipt: Account, member: Account) -> (RootCall, Vec<PrivateWitness>) {
    let entry: sacco_ledger_core::transition::register::Entry =
        sacco_ledger_core::codec::decode(receipt.data.shard(PROGRAM)).expect("receipt");
    let ctx = confirmation(entry.confirmation_digest());
    let witnesses = ctx
        .accounts
        .iter()
        .zip([(7, receipt), (6, member), (16, Account::default())])
        .map(|(keys, (tag, account))| {
            let ask = AuthorizationSecretKey([tag; 32]);
            let nsk = NullifierSecretKey::from(&ask);
            PrivateWitness {
                vpk: keys.viewing.clone(),
                identifier: keys.identifier,
                random_seed: [tag + 32; 32],
                kind: WitnessKind::Regular { ask: Some(ask) },
                nullifier: NullifierWitness::Update {
                    account,
                    nsk,
                    view_tag: nssa_core::EncryptedAccountData::compute_view_tag(
                        &keys.nullifier,
                        &keys.viewing,
                    ),
                    membership_proof: (0, vec![]),
                },
            }
        })
        .collect();
    let root = RootCall {
        program_account_id: PROGRAM,
        shard_selectors: confirm_roles(&ctx)
            .iter()
            .map(|role| ProgramShardSelector {
                account_id: role.account_id,
                program_account_id: PROGRAM,
            })
            .collect(),
        instruction_data: encode(&confirm_call(&ctx)),
        authorized_accounts: vec![],
    };
    (root, witnesses)
}
