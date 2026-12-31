//! Local development wallet only. Each signed prompt covers one exact ledger instruction.
use super::*;
use sacco_ledger_core::{
    transition::{
        deposit::ConfirmationV1,
        loan::{ApplicationV1, VoteV1},
        register::{DisbursementV1, RepaymentV1, Transfer},
    },
    Loan, LoanStatus,
};
use std::time::Instant;

pub fn review(root: &Path, role: &str, label: &str, data: &[u8]) -> Result<()> {
    if std::env::var("SACCO_UI_PILOT").as_deref() != Ok("1") {
        return Ok(());
    }
    let base = root.join(role);
    let automated = std::env::var("SACCO_AUTO_TEST").as_deref() == Ok("1");
    let key = if automated {
        ensure!(std::env::var("QT_QPA_PLATFORM").as_deref() == Ok("offscreen"));
        if !base.exists() {
            ensure!(Command::new("ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(&base)
                .status()?
                .success());
        }
        base.clone()
    } else {
        // The trusted launcher pins public keys. Private keys stay in the user's agent.
        let dir = std::path::PathBuf::from(std::env::var("SACCO_ENROLLED_KEYS")?);
        ensure!(dir.is_absolute());
        dir.join(role).with_extension("pub")
    };
    let public = fs::read_to_string(key.with_extension("pub"))?;
    ensure!(public.lines().count() == 1 && public.starts_with("ssh-ed25519 "));
    let allowed = base.with_extension("allowed");
    let enrollment = format!("{role} {}", public.trim());
    if allowed.exists() {
        ensure!(
            fs::read_to_string(&allowed)? == enrollment,
            "enrollment changed"
        );
    } else {
        fs::write(&allowed, enrollment)?;
    }
    let mut nonce = [0u8; 32];
    getrandom::fill(&mut nonce).map_err(|_| anyhow::anyhow!("nonce"))?;
    let challenge = register::digest(&encode(&(
        b"sacco/ui/v1",
        nonce,
        role.to_string(),
        label.to_string(),
        register::digest(data),
    )));
    let started = Instant::now();
    let mut gui = Command::new("timeout")
        .args(["60", "python3", "modules/sacco_ui/pilot.py", role, label])
        .arg(&key)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    gui.stdin
        .take()
        .context("challenge")?
        .write_all(&challenge)?;
    let reply = gui.wait_with_output()?;
    ensure!(
        reply.status.success() && reply.stdout.len() < 1024 && !reply.stdout.is_empty(),
        "request cancelled"
    );
    let sig = base.with_extension("sig");
    fs::write(&sig, reply.stdout)?;
    let mut verifier = Command::new("ssh-keygen")
        .args(["-Y", "verify", "-q", "-f"])
        .arg(allowed)
        .args(["-I", role, "-n", "sacco-local-v1", "-s"])
        .arg(sig)
        .stdin(Stdio::piped())
        .spawn()?;
    verifier
        .stdin
        .take()
        .context("verify")?
        .write_all(&challenge)?;
    ensure!(
        verifier.wait()?.success() && started.elapsed().as_secs() < 60,
        "login denied"
    );
    println!("Qt signed request verified for {role} - {label}");
    Ok(())
}

pub fn ready(socket: &Path, operation: u8) -> Result<Option<std::process::Child>> {
    use std::io::Read;
    if std::env::var_os("SACCO_NATIVE_APP").is_none() {
        return Ok(None);
    }
    let mut app = Command::new(std::env::var("SACCO_PILOT_APP")?)
        .env("SACCO_PRIVATE_SOCKET", socket)
        .env("SACCO_PREPARE", operation.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut signal = [0; 1];
    app.stdout
        .as_mut()
        .context("gui")?
        .read_exact(&mut signal)?;
    ensure!(signal == [1]);
    Ok(Some(app))
}

pub struct Flow<'a> {
    pub root: &'a Path,
    pub wallet: &'a mut WalletCore,
    pub program: &'a ProgramWithDependencies,
    pub id: AccountId,
    pub sacco: AccountId,
    pub admin: AccountId,
    pub officers: [AccountId; 2],
}
impl Flow<'_> {
    async fn submit(
        &mut self,
        role: &str,
        label: &str,
        roles: Vec<Role>,
        ix: Instruction,
    ) -> Result<()> {
        let data = encode(&ix);
        review(
            self.root,
            role,
            label,
            &encode(&(self.id, self.sacco, &data)),
        )?;
        let (hash, _) = self
            .wallet
            .send_privacy_preserving_tx(
                roles
                    .into_iter()
                    .map(|r| r.select_program_shard(self.id))
                    .collect(),
                data,
                self.program,
            )
            .await
            .context("private submission")?;
        let (tx, height) = self.wallet.poll_transaction(hash).await?;
        self.wallet.sync_to_block(height).await?;
        let LeeTransaction::PrivacyPreserving(tx) = tx else {
            bail!("unexpected public transaction")
        };
        ensure!(tx.message.public_actions.iter().all(|a| [
            self.sacco,
            self.admin,
            self.officers[0],
            self.officers[1],
            register::anchor_id(self.id, self.sacco)
        ]
        .contains(&a.account_id)));
        println!("Private action included at block {height} - {label}");
        Ok(())
    }
    fn loan(&self, id: AccountId) -> Result<Loan> {
        Ok(decode(
            self.wallet
                .private_account_state(id)
                .context("loan")?
                .data
                .shard(self.id)
                .as_ref(),
        )?)
    }
    pub async fn run(
        &mut self,
        ctx: &DepositContextV1,
        identity: PrivateAccount,
        officer: Option<AccountId>,
        entry: Entry,
    ) -> Result<()> {
        use Role::{PrivateOwned as P, Public as S, PublicNoSign as U};
        let [member, receipt, book] = ctx.accounts.clone();
        let m = member.id();
        let s = self.sacco;
        let confirmation = ConfirmationV1 {
            accounts: [receipt.clone(), member.clone(), identity.clone()],
            sacco: s,
            expected: entry.confirmation_digest(),
        };
        self.submit(
            "Member",
            "Confirm deposit of UGX 100000",
            vec![P(receipt.id()), P(m), P(identity.id())],
            Instruction::ConfirmDeposit {
                private_v1: encode(&confirmation),
            },
        )
        .await?;
        let confirmed: Entry = decode(
            self.wallet
                .private_account_state(receipt.id())
                .context("confirmed")?
                .data
                .shard(self.id)
                .as_ref(),
        )?;
        ensure!(confirmed.request.payment.confirmed_by_member);
        for reject in [true, false] {
            let loan = private(self.wallet)?;
            let l = loan.id();
            let application = ApplicationV1 {
                member: member.clone(),
                loan: loan.clone(),
                applicant: identity.clone(),
                officer,
                amount: 200000,
                purpose: "school fees".into(),
                required_approvals: 2,
                evidence_bytes: 46,
            };
            self.submit(
                "Member",
                "Apply for UGX 200000 for school fees",
                vec![U(s), P(m), P(l), P(identity.id())],
                Instruction::ApplyLoan {
                    private_v1: encode(&application),
                },
            )
            .await?;
            ensure!(self.loan(l)?.status == LoanStatus::Applied);
            for (role, voter) in ["OfficerA", "OfficerB"].into_iter().zip(self.officers) {
                let prior = self.loan(l)?;
                let expected = if reject {
                    prior.rejection_digest(l, voter)
                } else {
                    prior.approval_digest(l, voter)
                };
                let private_v1 = encode(&VoteV1 {
                    loan: loan.clone(),
                    expected,
                });
                let (label, ix) = if reject {
                    (
                        "Reject UGX 200000 loan",
                        Instruction::RejectLoan { private_v1 },
                    )
                } else {
                    (
                        "Approve UGX 200000 loan",
                        Instruction::ApproveLoan { private_v1 },
                    )
                };
                self.submit(role, label, vec![U(s), P(l), S(voter)], ix)
                    .await?;
                if reject {
                    break;
                }
            }
            if reject {
                ensure!(self.loan(l)?.status == LoanStatus::Rejected);
                continue;
            }
            ensure!(self.loan(l)?.status == LoanStatus::Approved);
            let anchor = register::anchor_id(self.id, s);
            let admin = self.admin;
            let roles = |r| vec![U(s), P(m), P(l), S(admin), P(r), P(book.id()), U(anchor)];
            let out = private(self.wallet)?;
            let payout = DisbursementV1 {
                accounts: [member.clone(), loan.clone(), out.clone(), book.clone()],
                transfer: Transfer {
                    request_id: [11; 32],
                    provider: "BANK".into(),
                    destination: "recipient-1".into(),
                    reference: "OUT-0001".into(),
                    principal: 200000,
                },
                evidence_cid: "bafy-disbursement".into(),
                enroll: false,
                expected: 1,
                history: vec![],
            };
            self.submit(
                "Treasurer",
                "Record UGX 200000 loan payout",
                roles(out.id()),
                Instruction::DisburseLoan {
                    private_v1: encode(&payout),
                },
            )
            .await?;
            ensure!(self.loan(l)?.status == LoanStatus::Disbursed);
            let incoming = private(self.wallet)?;
            let repayment = RepaymentV1 {
                accounts: [member.clone(), loan, incoming.clone(), book.clone()],
                request_id: [14; 32],
                provider: "MTN".into(),
                destination: "pilot".into(),
                reference: "IN-0001".into(),
                amount: 200000,
                expected: 1,
                history: vec![],
                deposits: vec![entry.clone()],
            };
            self.submit(
                "Treasurer",
                "Record UGX 200000 loan repayment",
                roles(incoming.id()),
                Instruction::RecordRepayment {
                    private_v1: encode(&repayment),
                },
            )
            .await?;
            let paid = self.loan(l)?;
            ensure!(paid.status == LoanStatus::Repaid && paid.repaid_amount == 200000);
            println!("Private loan verified as repaid");
        }
        Ok(())
    }
}
