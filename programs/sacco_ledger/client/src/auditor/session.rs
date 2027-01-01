//! Trusted wallet process only. Never deserialize these inputs from the reader.
use super::{
    decode, digest, encode, Account, Challenge, Error, Head, PrivateAction, PublicKey, Record,
    Sacco, Selection, Signature,
};
use common::transaction::LeeTransaction;
use lee::ProgramShardSelector;
use std::time::{Duration, Instant};
use wallet::WalletCore;

/// The host must independently verify the latest action and finalized height.
/// Change the grant identifier on login, revocation or scope change.
pub struct Grant {
    pub selection: Selection,
    pub session: [u8; 32],
    pub finalized: u64,
    pub action_block: u64,
}

/// Private, temporary values supplied by a trusted synchronized wallet.
pub struct Snapshot<'a> {
    pub synced: u64,
    pub tip: u64,
    pub live: Sacco,
    pub notes: Vec<PrivateAction>,
    pub account: &'a Account,
}

impl Grant {
    fn validate(&self, synced: u64, tip: u64) -> Result<(), Error> {
        if self.session == [0; 32]
            || self.action_block == 0
            || self.action_block > self.finalized
            || synced != self.finalized
            || tip != self.finalized
        {
            return Err(Error::Denied);
        }
        Ok(())
    }

    /// Fail closed if the sequencer or wallet has moved away from the host checkpoint.
    /// No sync, key export, transaction or arbitrary account lookup by the reader.
    pub async fn load<'a>(&self, wallet: &'a WalletCore) -> Result<Snapshot<'a>, Error> {
        let snapshot = self.load_finalized(wallet).await?;
        if !self.selection.permitted(&snapshot.live) {
            return Err(Error::Denied);
        }
        Ok(snapshot)
    }

    // Validates ledger freshness only. Each caller must enforce its own reader policy.
    pub(crate) async fn load_finalized<'a>(
        &self,
        wallet: &'a WalletCore,
    ) -> Result<Snapshot<'a>, Error> {
        let unavailable = |_| Error::Missing;
        let synced = wallet.storage().last_synced_block();
        self.validate(
            synced,
            wallet.get_last_block_id().await.map_err(unavailable)?,
        )?;
        let s = &self.selection;
        let public = wallet
            .get_account_view(ProgramShardSelector::new(s.sacco, s.program))
            .await
            .map_err(unavailable)?;
        let live: Sacco =
            decode(public.data.shard(s.program).as_ref()).map_err(|_| Error::Inconsistent)?;
        let account = wallet
            .private_account_state(s.account)
            .ok_or(Error::Missing)?;
        let block = wallet
            .get_block(self.action_block)
            .await
            .map_err(unavailable)?
            .ok_or(Error::Missing)?;
        if block.header.block_id != self.action_block {
            return Err(Error::Inconsistent);
        }
        let mut notes = Vec::new();
        for tx in block.body.transactions {
            if let LeeTransaction::PrivacyPreserving(tx) = tx {
                notes.extend(
                    tx.message
                        .private_actions
                        .into_iter()
                        .filter(|a| Head::from_verified(a) == s.current),
                );
            }
        }
        self.validate(
            synced,
            wallet.get_last_block_id().await.map_err(unavailable)?,
        )?;
        Ok(Snapshot {
            synced,
            tip: self.finalized,
            live,
            notes,
            account,
        })
    }
}

/// Keep one instance per authenticated reader. Drop it on logout or revocation.
#[derive(Default)]
pub struct Session(Option<Pending>);

struct Pending {
    challenge: Challenge,
    context: [u8; 32],
    started: Instant,
    ttl: Duration,
}

fn context(grant: &Grant, live: &Sacco) -> [u8; 32] {
    let s = &grant.selection;
    digest(&encode(&(
        grant.session,
        grant.finalized,
        grant.action_block,
        s.program,
        s.sacco,
        s.member,
        s.account,
        s.kind,
        s.supervisor,
        &s.current,
        live,
    )))
}

impl Session {
    /// Use this entry point inside the authenticated wallet process.
    pub async fn open(&mut self, wallet: &WalletCore, grant: Grant) -> Result<[u8; 32], Error> {
        self.cancel();
        let view = grant.load(wallet).await?;
        self.begin(grant, &view, Duration::from_secs(60))
    }

    /// The host refreshes the grant independently. Take the request before
    /// any await so a failed or cancelled network lookup also consumes it.
    pub async fn complete(
        &mut self,
        wallet: &WalletCore,
        fresh: &Grant,
        identity: &PublicKey,
        signature: &Signature,
    ) -> Result<Record, Error> {
        let mut once = Self(Some(self.0.take().ok_or(Error::Denied)?));
        let view = fresh.load(wallet).await?;
        once.finish(fresh, &view, identity, signature)
    }

    pub fn cancel(&mut self) {
        self.0 = None;
    }

    /// Only the read digest leaves the host. Replace any earlier challenge.
    pub fn begin(
        &mut self,
        grant: Grant,
        view: &Snapshot<'_>,
        ttl: Duration,
    ) -> Result<[u8; 32], Error> {
        self.cancel();
        grant.validate(view.synced, view.tip)?;
        if ttl.is_zero() || ttl > Duration::from_secs(60) || !grant.selection.permitted(&view.live)
        {
            return Err(Error::Denied);
        }
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|_| Error::Denied)?;
        let context = context(&grant, &view.live);
        let challenge = grant.selection.challenge(nonce)?;
        let message = challenge.message();
        self.0 = Some(Pending {
            challenge,
            context,
            started: Instant::now(),
            ttl,
        });
        Ok(message)
    }

    /// Consume before checking, even on an invalid signature or stale grant.
    pub fn finish(
        &mut self,
        fresh: &Grant,
        view: &Snapshot<'_>,
        identity: &PublicKey,
        signature: &Signature,
    ) -> Result<Record, Error> {
        let pending = self.0.take().ok_or(Error::Denied)?;
        fresh.validate(view.synced, view.tip)?;
        if pending.started.elapsed() >= pending.ttl || pending.context != context(fresh, &view.live)
        {
            return Err(Error::Denied);
        }
        pending.challenge.read(
            &view.live,
            &fresh.selection.current,
            identity,
            signature,
            &view.notes,
            view.account,
        )
    }
}
