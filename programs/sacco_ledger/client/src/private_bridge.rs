//! Linux pilot. Only the trusted host creates tickets or supplies wallet inputs.
//! Call from a dedicated blocking worker. One connection consumes one ticket.
use crate::auditor::{
    session::{Grant, Session},
    Record,
};
use crate::savings_signatures::SavingsSignatures;
use lee::{
    privacy_preserving_transaction::circuit::ProgramWithDependencies, program::Program, PublicKey,
    Signature,
};
use sacco_ledger_core::{
    codec::encode,
    transition::register::{
        anchor_id, digest,
        savings::grouped::{slot, Request, KINDS},
    },
    AccountId, Instruction,
};
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};
use wallet::{AccountIdentity, WalletCore};

#[cfg(test)]
#[path = "private_bridge_tests.rs"]
mod tests;

pub mod local_host;

/// Create an isolated endpoint inside a fresh directory in the trusted
/// host's runtime area. The host owns cleanup after its session ends.
pub fn listen(directory: &std::path::Path) -> io::Result<std::os::unix::net::UnixListener> {
    use std::os::unix::fs::DirBuilderExt;
    if !directory.is_absolute() {
        return Err(denied());
    }
    std::fs::DirBuilder::new().mode(0o700).create(directory)?;
    std::os::unix::net::UnixListener::bind(directory.join("wallet.sock"))
}

struct Ticket {
    token: [u8; 32],
    operation: u8,
    issued: std::time::Instant,
}

impl Ticket {
    fn new(operation: u8) -> io::Result<Self> {
        let mut token = [0; 32];
        getrandom::fill(&mut token).map_err(|_| io::Error::other("random source unavailable"))?;
        Ok(Self {
            token,
            operation,
            issued: std::time::Instant::now(),
        })
    }

    /// Deliver privately to the already authenticated app instance.
    #[must_use]
    pub fn reference(&self) -> String {
        use std::fmt::Write as _;
        self.token
            .iter()
            .fold(String::with_capacity(64), |mut s, b| {
                let _ = write!(s, "{b:02x}");
                s
            })
    }

    fn accept(self, stream: &mut UnixStream, operation: u8) -> io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut frame = [0; 34];
        let mut input = Vec::new();
        stream.take(frame.len() as u64).read_to_end(&mut input)?;
        frame[0] = operation;
        frame[1..33].copy_from_slice(&self.token);
        if self.issued.elapsed() >= Duration::from_secs(60)
            || self.operation != operation
            || input != frame[..33]
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }
}

fn projection(record: Record) -> Value {
    match record {
        Record::Balances { savings, shares } => {
            json!({"kind":"balances","savings":savings.to_string(),"shares":shares.to_string()})
        }
        Record::Deposit {
            category,
            amount,
            confirmed,
        } => {
            json!({"kind":"deposit","category":category,"amount":amount.to_string(),"confirmed":confirmed})
        }
        Record::Loan {
            principal,
            repaid,
            status,
        } => {
            json!({"kind":"loan","principal":principal.to_string(),"repaid":repaid.to_string(),"status":status})
        }
        Record::Disbursement { principal } => {
            json!({"kind":"disbursement","principal":principal.to_string()})
        }
        Record::Repayment { amount } => json!({"kind":"repayment","amount":amount.to_string()}),
    }
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

/// A grant is fixed before handing the reference to the application.
pub struct Inspection {
    ticket: Ticket,
    grant: Grant,
}

impl Inspection {
    #[must_use]
    pub fn reference(&self) -> String {
        self.ticket.reference()
    }

    pub fn new(grant: Grant) -> io::Result<Self> {
        Ok(Self {
            ticket: Ticket::new(1)?,
            grant,
        })
    }

    /// The trusted signer confirms the approved scope. Refresh independently
    /// after signing, never from reader-supplied data.
    pub async fn serve(
        self,
        mut stream: UnixStream,
        wallet: &WalletCore,
        sign: impl FnOnce([u8; 32]) -> Option<(PublicKey, Signature)>,
        refresh: impl FnOnce() -> Option<Grant>,
    ) -> io::Result<()> {
        self.ticket.accept(&mut stream, 1)?;
        let mut session = Session::default();
        let message = session
            .open(wallet, self.grant)
            .await
            .map_err(|_| denied())?;
        let (identity, signature) = sign(message).ok_or_else(denied)?;
        let current = refresh().ok_or_else(denied)?;
        let record = session
            .complete(wallet, &current, &identity, &signature)
            .await
            .map_err(|_| denied())?;
        stream.write_all(projection(record).to_string().as_bytes())
    }
}

/// Both officers sign the same exact review, with distinct role labels.
/// The host authenticates the network, deployed program and approval context.
#[must_use]
pub fn approval_message(request: &Request, reviewer: bool) -> [u8; 32] {
    digest(&encode(&(b"sacco/grouped/wallet/v1", reviewer, request)))
}

pub struct Report {
    ticket: Ticket,
    request: Request,
    program: Program,
}

/// Immutable binding issued only after the wallet finishes uploading this guest.
pub struct Deployment(AccountId, Program);

impl Deployment {
    pub async fn deploy(
        wallet: &WalletCore,
        header: AccountId,
        segments: &[AccountId],
        guest: Program,
        payer: AccountId,
    ) -> anyhow::Result<Self> {
        let id = wallet::program_facades::program_loader::ProgramLoader(wallet)
            .deploy(header, segments, guest.elf().to_vec(), true, Some(payer))
            .await?;
        Ok(Self(id, guest))
    }
    #[must_use]
    pub fn id(&self) -> AccountId {
        self.0
    }

    pub fn report(&self, request: Request, approvals: &SavingsSignatures) -> io::Result<Report> {
        Report::checked(request, self.0, self.1.clone(), approvals)
    }
}

impl Report {
    #[must_use]
    pub fn reference(&self) -> String {
        self.ticket.reference()
    }

    pub fn new(
        request: Request,
        program_id: AccountId,
        program: Program,
        approvals: &SavingsSignatures,
    ) -> io::Result<Self> {
        if AccountId::from_builtin_program(program.id()) != program_id {
            return Err(denied());
        }
        Self::checked(request, program_id, program, approvals)
    }

    fn checked(
        request: Request,
        program_id: AccountId,
        program: Program,
        approvals: &SavingsSignatures,
    ) -> io::Result<Self> {
        let people = &request.people;
        if request.program != program_id
            || people.preparer == people.reviewer
            || !approvals.signed_by(people.preparer, approval_message(&request, false))
            || !approvals.signed_by(people.reviewer, approval_message(&request, true))
        {
            return Err(denied());
        }
        request.clone().ledger_review().map_err(|_| denied())?;
        roles(&request)?;
        Ok(Self {
            ticket: Ticket::new(if request.settle { 3 } else { 2 })?,
            request,
            program,
        })
    }

    /// The host must reserve the intent durably before submission. A lost
    /// response requires reconciliation. No automatic retry or public route.
    pub async fn serve(
        self,
        mut stream: UnixStream,
        wallet: &WalletCore,
        reserve: impl FnOnce(&Request) -> bool,
    ) -> io::Result<()> {
        let r = self.request;
        self.ticket
            .accept(&mut stream, if r.settle { 3 } else { 2 })?;
        let ids = roles(&r)?;
        let mut accounts = Vec::with_capacity(9);
        for (i, id) in ids.into_iter().enumerate() {
            let identity = match i {
                0 => wallet.resolve_private_account(id).ok_or_else(denied)?,
                7 | 8 => AccountIdentity::Public(id),
                _ => AccountIdentity::PublicNoSign(id),
            };
            accounts.push(identity.select_program_shard(r.program));
        }
        let instruction = encode(&Instruction::PublishGroupedTotals {
            private_v1: encode(&r),
        });
        let program = ProgramWithDependencies::new(self.program, r.program, Default::default());
        if !reserve(&r) {
            return Err(denied());
        }
        let (hash, _) = wallet
            .send_privacy_preserving_tx(accounts, instruction, &program)
            .await
            .map_err(|_| denied())?;
        stream.write_all(
            json!({"status":"pending","transaction":hash.to_string()})
                .to_string()
                .as_bytes(),
        )
    }
}

fn roles(r: &Request) -> io::Result<Vec<AccountId>> {
    let mut ids = vec![r.register.id(), anchor_id(r.program, r.sacco()), r.sacco()];
    for (kind, number) in KINDS.into_iter().zip(r.public.numbers) {
        ids.push(slot(
            r.program,
            r.sacco(),
            kind,
            number.checked_add(1).ok_or_else(denied)?,
        ));
    }
    ids.extend([r.people.preparer, r.people.reviewer]);
    if ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id)) {
        return Err(denied());
    }
    Ok(ids)
}
