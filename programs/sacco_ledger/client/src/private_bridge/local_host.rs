//! Local pilot only. No imported wallet, public endpoint or persistent member data.
use super::{denied, listen, Grant, Inspection, PublicKey, Signature, Ticket, WalletCore};
use anyhow::{ensure, Context, Result};
use std::{
    fs::{DirBuilder, File},
    io::{Read, Write},
    net::Shutdown,
    os::unix::{
        fs::DirBuilderExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub mod member;

const RPC: &str = "http://127.0.0.1:3040/";

/// Owns an isolated wallet and listener for a single trusted pilot process.
/// The app never supplies a record selection, wallet path or checkpoint.
pub struct Host {
    wallet: WalletCore,
    listener: UnixListener,
    endpoint: PathBuf,
}

impl Host {
    pub async fn start(root: &Path) -> Result<Self> {
        ensure!(
            root.is_absolute() && std::env::var("RISC0_DEV_MODE").as_deref() == Ok("1"),
            "local development only"
        );
        DirBuilder::new().mode(0o700).create(root)?;
        let config = root.join("wallet_config.json");
        let mut settings = wallet::config::WalletConfig::default();
        settings.sequencer.sequencer_addr = RPC.parse()?;
        serde_json::to_writer(File::create_new(&config)?, &settings)?;
        let (mut wallet, _) =
            WalletCore::new_init_storage(config, root.join("pilot.storage"), None, "")?;
        ensure!(
            wallet.config().sequencer.sequencer_addr.as_str() == RPC,
            "unexpected endpoint"
        );
        // A fresh unfunded local account. Never import a mnemonic or expose the ID.
        let (id, _) = wallet.create_new_account_private(None);
        ensure!(
            wallet.resolve_private_account(id).is_some(),
            "private account unavailable"
        );
        Self::attach(root, wallet).await
    }

    /// Bind the pilot's own pre-provisioned local wallet after deployment.
    pub async fn attach(root: &Path, mut wallet: WalletCore) -> Result<Self> {
        ensure!(
            root.is_absolute()
                && std::env::var("RISC0_DEV_MODE").as_deref() == Ok("1")
                && wallet.config().sequencer.sequencer_addr.as_str() == RPC
                && wallet.storage_path() == &root.join("pilot.storage"),
            "isolated local wallet required"
        );
        let height = wallet.get_last_block_id().await?;
        wallet.sync_to_block(height).await?;
        ensure!(
            wallet.storage().last_synced_block() == height,
            "incomplete sync"
        );
        let directory = root.join("channel");
        let listener = listen(&directory)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            wallet,
            listener,
            endpoint: directory.join("wallet.sock"),
        })
    }

    #[must_use]
    pub fn socket(&self) -> &Path {
        &self.endpoint
    }

    /// Take a fresh pilot checkpoint after interactive sign-in, before issuing a grant.
    pub async fn checkpoint(&self) -> Result<u64> {
        self.wallet.get_last_block_id().await
    }

    async fn next(&self) -> Result<UnixStream> {
        let start = Instant::now();
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => return Ok(stream),
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(60) =>
                {
                    tokio::time::sleep(Duration::from_millis(10)).await
                }
                Err(_) => return Err(denied().into()),
            }
        }
    }

    /// Only the trusted application host invokes this with an independently
    /// approved grant. Deliver the reference privately to the authenticated app.
    pub async fn inspect(
        &mut self,
        grant: Grant,
        deliver: impl FnOnce(&Path, String) -> Result<()>,
        sign: impl FnOnce([u8; 32]) -> Option<(PublicKey, Signature)>,
        refresh: impl FnOnce() -> Option<Grant>,
    ) -> Result<()> {
        let height = self.wallet.get_last_block_id().await?;
        ensure!(height == grant.finalized, "stale grant");
        self.wallet.sync_to_block(height).await?;
        grant.load(&self.wallet).await.map_err(|_| denied())?;
        let approved = Inspection::new(grant)?;
        deliver(self.socket(), approved.reference())?;
        approved
            .serve(self.next().await?, &self.wallet, sign, refresh)
            .await?;
        Ok(())
    }

    /// One synthetic health permission, separate from all financial operations.
    /// Accept it once, then verify that replay and a read using it are refused.
    pub async fn verify(&self) -> Result<u64> {
        let ticket = Ticket::new(0)?;
        let mut frame = [0; 33];
        frame[1..].copy_from_slice(&ticket.token);
        let mut current = Some(ticket);
        for attempt in 0..3 {
            if attempt == 2 {
                // Even a fresh health reference must never authorize a record read.
                let other = Ticket::new(0)?;
                frame[0] = 1;
                frame[1..].copy_from_slice(&other.token);
                current = Some(other);
            }
            let mut client = UnixStream::connect(self.socket())?;
            client.set_read_timeout(Some(Duration::from_secs(5)))?;
            client.write_all(&frame)?;
            client.shutdown(Shutdown::Write)?;
            let mut server = self.next().await?;
            let allowed = if let Some(issued) = current.take() {
                issued.accept(&mut server, 0).is_ok()
            } else {
                server.set_read_timeout(Some(Duration::from_secs(5)))?;
                let mut rejected = [0; 33];
                server.read_exact(&mut rejected)?;
                false
            };
            server.write_all(if allowed { b"ready" } else { b"denied" })?;
            drop(server);
            let mut answer = String::new();
            client.read_to_string(&mut answer)?;
            ensure!(
                answer == if attempt == 0 { "ready" } else { "denied" },
                "permission check failed"
            );
        }
        let height = self
            .wallet
            .get_last_block_id()
            .await
            .context("local sequencer")?;
        ensure!(
            height >= self.wallet.storage().last_synced_block(),
            "height rolled back"
        );
        Ok(height)
    }
}
