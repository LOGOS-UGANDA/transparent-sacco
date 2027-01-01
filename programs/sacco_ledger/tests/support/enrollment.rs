//! Private enrollment inputs for the test ledger and compiled guest.
use super::deposit::{aid, descriptor, meta, unsigned, PROGRAM};
use nssa_core::{account::AccountId, program::AccountMeta};
use sacco_ledger_core::{
    codec::encode,
    transition::roster::{anchor_id, EnrollmentV1},
    Instruction,
};

pub fn enrollment(
    tag: u8,
    identity: u8,
    previous: Vec<AccountId>,
    initialize: bool,
) -> EnrollmentV1 {
    EnrollmentV1 {
        member: descriptor(tag),
        roster: descriptor(12),
        identity: aid(identity),
        officer: None,
        previous,
        initialize,
    }
}

pub fn accounts(ctx: &EnrollmentV1) -> [AccountMeta; 5] {
    [
        unsigned(aid(1)),
        meta(ctx.member.id()),
        meta(aid(2)),
        meta(ctx.roster.id()),
        unsigned(anchor_id(PROGRAM, aid(1))),
    ]
}

pub fn call(ctx: &EnrollmentV1) -> Instruction {
    Instruction::AddMember {
        private_v1: encode(ctx),
    }
}

pub fn registration_fixture() -> (
    nssa_core::execution_state::RootCall,
    Vec<nssa_core::PrivateWitness>,
) {
    use nssa_core::{
        account::ProgramShardSelector, execution_state::RootCall, AuthorizationSecretKey,
        NullifierWitness, PrivateWitness, WitnessKind,
    };
    let mut ctx = enrollment(6, 16, vec![], true);
    ctx.identity = descriptor(16).id();
    let witnesses = [(&ctx.member, 6), (&ctx.roster, 12)]
        .into_iter()
        .map(|(keys, n)| PrivateWitness {
            vpk: keys.viewing.clone(),
            identifier: keys.identifier,
            random_seed: [n; 32],
            kind: WitnessKind::Regular {
                ask: Some(AuthorizationSecretKey([n; 32])),
            },
            nullifier: NullifierWitness::Init {
                npk: keys.nullifier,
                commitment_root: [8; 32],
            },
        })
        .collect();
    let root = RootCall {
        program_account_id: PROGRAM,
        shard_selectors: accounts(&ctx)
            .map(|meta| ProgramShardSelector {
                account_id: meta.account_id,
                program_account_id: PROGRAM,
            })
            .to_vec(),
        instruction_data: encode(&call(&ctx)),
        authorized_accounts: vec![aid(2)],
    };
    (root, witnesses)
}
