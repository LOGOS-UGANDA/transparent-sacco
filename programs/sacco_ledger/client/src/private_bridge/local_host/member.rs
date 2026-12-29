//! Trusted host only. Never populate enrollment or scope from the socket.
use super::{denied, Grant, Host, Path, PublicKey, Result, Signature, Ticket};
use crate::auditor::Record;
use sacco_ledger_core::{
    codec::{decode, encode},
    transition::register::digest,
    AccountId, Member,
};
use std::{io::Write, time::Duration};

/// Trusted login service binds a private identity to an enrolled signing key.
/// Rotate session on logout, key change or revocation.
#[derive(Clone, PartialEq, Eq)]
pub struct Enrollment {
    pub identity: AccountId,
    pub signer: AccountId,
    pub session: [u8; 32],
}

impl Host {
    /// Read only. The shared selection's supervisor field is ignored for this operation.
    /// The resolver must independently check the active login for this SACCO and member.
    pub async fn read_member(
        &mut self,
        grant: Grant,
        resolve: impl Fn(AccountId, AccountId) -> Option<Enrollment>,
        deliver: impl FnOnce(&Path, String) -> Result<()>,
        sign: impl FnOnce([u8; 32]) -> Option<(PublicKey, Signature)>,
    ) -> Result<()> {
        let s = &grant.selection;
        let login = resolve(s.sacco, s.member).ok_or_else(denied)?;
        if login.session != grant.session
            || grant.session == [0; 32]
            || self.wallet.get_last_block_id().await? != grant.finalized
        {
            return Err(denied().into());
        }
        self.wallet.sync_to_block(grant.finalized).await?;
        self.member_record(&grant, &login).await?;
        let ticket = Ticket::new(4)?;
        let issued = ticket.issued;
        deliver(self.socket(), ticket.reference())?;
        let mut stream = self.next().await?;
        ticket.accept(&mut stream, 4)?;
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|_| denied())?;
        let message = digest(&encode(&(
            b"sacco/member/read/v1",
            nonce,
            grant.session,
            (s.program, s.sacco, s.member, s.account, s.kind, &s.current),
            (
                login.identity,
                login.signer,
                grant.finalized,
                grant.action_block,
            ),
        )));
        let (key, signature) = sign(message).ok_or_else(denied)?;
        if AccountId::from(&key) != login.signer || !signature.is_valid_for(&message, &key) {
            return Err(denied().into());
        }
        let record = self.member_record(&grant, &login).await?;
        if resolve(s.sacco, s.member).as_ref() != Some(&login)
            || issued.elapsed() >= Duration::from_secs(60)
        {
            return Err(denied().into());
        }
        stream.write_all(super::super::projection(record).to_string().as_bytes())?;
        Ok(())
    }

    async fn member_record(&self, grant: &Grant, login: &Enrollment) -> Result<Record> {
        let s = &grant.selection;
        let state = grant
            .load_finalized(&self.wallet)
            .await
            .map_err(|_| denied())?;
        let account = self
            .wallet
            .private_account_state(s.member)
            .ok_or_else(denied)?;
        let member: Member =
            decode(account.data.shard(s.program).as_ref()).map_err(|_| denied())?;
        if !state.live.is_active
            || !state.live.is_verified
            || member.sacco_id != s.sacco
            || member.identity != login.identity
        {
            return Err(denied().into());
        }
        s.verified_record(&state.notes, state.account)
            .map_err(|_| denied().into())
    }
}
