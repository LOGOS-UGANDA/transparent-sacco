//! Synthetic private loan inputs for ledger and execution tests.
use super::deposit::{aid, descriptor, meta, unsigned, PROGRAM};
use nssa_core::{
    account::{Account, ProgramShardSelector},
    execution_state::RootCall,
    program::AccountMeta,
    AuthorizationSecretKey, EncryptedAccountData, NullifierSecretKey, NullifierWitness,
    PrivateWitness, WitnessKind,
};
use sacco_ledger_core::{codec::encode, transition::loan::ApplicationV1, Instruction};

pub fn request() -> ApplicationV1 {
    ApplicationV1 {
        member: descriptor(6),
        loan: descriptor(10),
        applicant: descriptor(16),
        officer: None,
        amount: 200_000,
        purpose: "school fees".into(),
        required_approvals: 2,
        evidence_bytes: 46,
    }
}

pub fn roles(ctx: &ApplicationV1) -> Vec<AccountMeta> {
    let mut roles = vec![unsigned(aid(1)), meta(ctx.member.id()), meta(ctx.loan.id())];
    if ctx.applicant.id() != ctx.member.id() {
        roles.push(meta(ctx.applicant.id()));
    }
    roles
}

pub fn call(ctx: &ApplicationV1) -> Instruction {
    Instruction::ApplyLoan {
        private_v1: encode(ctx),
    }
}

pub fn fixture(member: Account, identity: Account) -> (RootCall, Vec<PrivateWitness>) {
    let ctx = request();
    let root = RootCall {
        program_account_id: PROGRAM,
        authorized_accounts: vec![],
        shard_selectors: roles(&ctx)
            .into_iter()
            .map(|role| ProgramShardSelector {
                account_id: role.account_id,
                program_account_id: PROGRAM,
            })
            .collect(),
        instruction_data: encode(&call(&ctx)),
    };
    let witnesses = [(6, Some(member)), (10, None), (16, Some(identity))]
        .into_iter()
        .map(|(tag, account)| {
            let keys = descriptor(tag);
            let ask = AuthorizationSecretKey([tag; 32]);
            let nullifier = match account {
                Some(account) => NullifierWitness::Update {
                    account,
                    nsk: NullifierSecretKey::from(&ask),
                    view_tag: EncryptedAccountData::compute_view_tag(
                        &keys.nullifier,
                        &keys.viewing,
                    ),
                    membership_proof: (0, vec![]),
                },
                None => NullifierWitness::Init {
                    npk: keys.nullifier,
                    commitment_root: [8; 32],
                },
            };
            PrivateWitness {
                vpk: keys.viewing,
                identifier: keys.identifier,
                random_seed: [tag + 64; 32],
                kind: WitnessKind::Regular { ask: Some(ask) },
                nullifier,
            }
        })
        .collect();
    (root, witnesses)
}
