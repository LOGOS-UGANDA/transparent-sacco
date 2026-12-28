//! Private loan vote inputs for synthetic ledger and LEZ tests.
use super::deposit::{aid, descriptor, meta, unsigned, PROGRAM};
use nssa_core::{
    account::{Account, AccountId, ProgramShardSelector},
    execution_state::RootCall,
    program::AccountMeta,
    AuthorizationSecretKey, EncryptedAccountData, NullifierSecretKey, NullifierWitness,
    PrivateWitness, WitnessKind,
};
use sacco_ledger_core::{
    codec::{decode, encode},
    transition::loan::VoteV1,
    Instruction, Loan,
};

pub fn roles(sacco: AccountId, approver: AccountId) -> Vec<AccountMeta> {
    vec![unsigned(sacco), meta(descriptor(10).id()), meta(approver)]
}

fn payload(expected: [u8; 32]) -> Vec<u8> {
    encode(&VoteV1 {
        loan: descriptor(10),
        expected,
    })
}

pub fn call(expected: [u8; 32]) -> Instruction {
    Instruction::ApproveLoan {
        private_v1: payload(expected),
    }
}

pub fn reject_call(expected: [u8; 32]) -> Instruction {
    Instruction::RejectLoan {
        private_v1: payload(expected),
    }
}

pub fn review(loan: &Loan, approver: AccountId) -> Instruction {
    call(loan.approval_digest(descriptor(10).id(), approver))
}

pub fn rejection(loan: &Loan, approver: AccountId) -> Instruction {
    reject_call(loan.rejection_digest(descriptor(10).id(), approver))
}

pub fn fixture(
    account: Account,
    voter: u8,
    decision: fn(&Loan, AccountId) -> Instruction,
) -> (RootCall, Vec<PrivateWitness>) {
    let keys = descriptor(10);
    let loan: Loan = decode(account.data.shard(PROGRAM)).expect("private loan");
    let approver = aid(voter);
    let root = RootCall {
        program_account_id: PROGRAM,
        authorized_accounts: vec![approver],
        shard_selectors: roles(aid(1), approver)
            .into_iter()
            .map(|role| ProgramShardSelector {
                account_id: role.account_id,
                program_account_id: PROGRAM,
            })
            .collect(),
        instruction_data: encode(&decision(&loan, approver)),
    };
    let ask = AuthorizationSecretKey([10; 32]);
    let nullifier = NullifierWitness::Update {
        account,
        nsk: NullifierSecretKey::from(&ask),
        view_tag: EncryptedAccountData::compute_view_tag(&keys.nullifier, &keys.viewing),
        membership_proof: (0, vec![]),
    };
    let witness = PrivateWitness {
        vpk: keys.viewing,
        identifier: keys.identifier,
        random_seed: [voter + 96; 32],
        kind: WitnessKind::Regular { ask: Some(ask) },
        nullifier,
    };
    (root, vec![witness])
}
