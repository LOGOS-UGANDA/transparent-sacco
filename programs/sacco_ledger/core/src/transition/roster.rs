//! Private membership history. The authoritative digest stays on a private
//! shard. Administrators must retain the ordered list to prove its next update.
use super::register::{digest, PrivateAccount};
use crate::{
    codec::{decode, encode},
    AccountId, MAX_SACCO_MEMBERS,
};
use borsh::{BorshDeserialize, BorshSerialize};

#[derive(Clone, BorshDeserialize, BorshSerialize)]
pub struct EnrollmentV1 {
    pub member: PrivateAccount,
    pub roster: PrivateAccount,
    pub identity: AccountId,
    pub initialize: bool,
    /// Existing public IDs on first use, then the complete private history.
    pub previous: Vec<AccountId>,
    /// Admin verifies the public officer account or declares no officer role.
    pub officer: Option<AccountId>,
}

#[derive(Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Roster {
    pub sacco: AccountId,
    pub count: u32,
    pub history: [u8; 32],
}

#[must_use]
pub fn anchor_id(program: AccountId, sacco: AccountId) -> AccountId {
    let seed = digest(&encode(&(b"sacco/membership/anchor/v1", sacco)));
    AccountId::for_public_pda(&program, &nssa_core::program::PdaSeed::new(seed))
}

#[must_use]
pub fn commitment(sacco: AccountId, roster: AccountId) -> [u8; 32] {
    digest(&encode(&(b"sacco/membership/binding/v1", sacco, roster)))
}

#[must_use]
pub fn history(ids: &[AccountId]) -> [u8; 32] {
    digest(&encode(&(b"sacco/membership/list/v1", ids)))
}

#[must_use]
pub fn append(
    pre: &[u8],
    sacco: AccountId,
    identity: AccountId,
    mut previous: Vec<AccountId>,
    initialize: bool,
) -> Option<Vec<u8>> {
    assert!(previous.len() < MAX_SACCO_MEMBERS, "Member limit reached");
    if initialize {
        // The public SACCO effect verifies the seed against its legacy list.
        assert!(pre.is_empty(), "Roster must be new");
    } else {
        let roster: Roster = decode(pre).expect("Missing private roster");
        assert_eq!(roster.sacco, sacco, "Wrong roster SACCO");
        assert!(
            roster.count as usize == previous.len() && roster.history == history(&previous),
            "Incomplete or stale membership history"
        );
    }
    assert!(
        !previous.contains(&identity),
        "Member identity already registered"
    );
    previous.push(identity);
    Some(encode(&Roster {
        sacco,
        count: u32::try_from(previous.len()).expect("bounded member count"),
        history: history(&previous),
    }))
}
