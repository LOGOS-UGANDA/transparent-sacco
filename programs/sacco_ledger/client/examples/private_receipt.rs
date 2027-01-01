//! One disposable development network only. Never load an existing user's wallet.
use anyhow::{bail, ensure, Context, Result};
use common::transaction::LeeTransaction;
use lee::{
    privacy_preserving_transaction::circuit::ProgramWithDependencies, program::Program, PrivateKey,
    ProgramShardSelector, PublicKey, Signature,
};
use nssa_core::PrivateAccountKind;
use sacco_ledger_core::{
    codec::{decode, encode},
    effect::{Effect, SaccoEffect},
    transition::{
        register::{self, DepositContextV1, Entry, PrivateAccount},
        roster,
    },
    AccountId, DepositType, Instruction, Member, Sacco,
};
use sacco_ledger_local_client::{
    auditor::{session::Grant, Head, Kind, Selection},
    private_bridge::local_host::Host,
};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
use wallet::{AccountIdentity as Role, WalletCore};
const RPC: &str = "http://127.0.0.1:3040/";
const REF: &str = "PILOT-PRIVATE-1001";

fn prepare(root: &Path) -> Result<()> {
    fs::create_dir(root)?;
    let config = root.join("wallet_config.json");
    let mut settings = wallet::config::WalletConfig::default();
    settings.sequencer.sequencer_addr = RPC.parse()?;
    settings.seq_poll_timeout = Duration::from_millis(500);
    settings.seq_tx_poll_max_blocks = 80;
    settings.seq_poll_max_retries = 0;
    serde_json::to_writer(File::create_new(&config)?, &settings)?;
    let (mut w, _) = WalletCore::new_init_storage(config, root.join("pilot.storage"), None, "")?;
    let payer = w.create_new_account_public(None).0;
    w.store_persistent_data()?;
    write!(File::create_new(root.join("../payer"))?, "{payer}")?;
    Ok(())
}

fn private(w: &mut WalletCore) -> Result<PrivateAccount> {
    let id = w.create_new_account_private(None).0;
    let acc = w
        .storage()
        .key_chain()
        .private_account(id)
        .context("missing new account")?;
    let PrivateAccountKind::Regular(identifier) = acc.kind else {
        bail!("expected regular account")
    };
    let keys = PrivateAccount {
        nullifier: acc.key_chain.nullifier_public_key,
        viewing: acc.key_chain.viewing_public_key.clone(),
        identifier: *identifier,
    };
    ensure!(keys.id() == id);
    Ok(keys)
}

async fn publish(
    w: &WalletCore,
    program: AccountId,
    sacco: AccountId,
    admin: AccountId,
    ix: Instruction,
) -> Result<()> {
    let first = if matches!(ix, Instruction::RegisterSacco { .. }) {
        Role::Public(sacco)
    } else {
        Role::PublicNoSign(sacco)
    };
    let roles = vec![
        first.select_program_shard(program),
        Role::Public(admin).select_program_shard(program),
    ];
    let hash = w
        .send_pub_tx_paid_by(roles, encode(&ix), program, Some(admin))
        .await?;
    w.poll_transaction(hash).await?;
    Ok(())
}

#[path = "private_receipt/flow.rs"]
mod flow;
#[path = "private_receipt/grouped.rs"]
mod grouped;
async fn run(root: &Path, grouped: bool) -> Result<()> {
    let config = root.join("wallet_config.json");
    let cfg: wallet::config::WalletConfig = serde_json::from_reader(File::open(&config)?)?;
    ensure!(cfg.sequencer.sequencer_addr.as_str() == RPC);
    let mut w = WalletCore::new_update_chain(config, root.join("pilot.storage"), None)?;
    let admin: AccountId = fs::read_to_string(root.join("../payer"))?
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid payer"))?;
    ensure!(w.get_account_public_signing_key(admin).is_some());
    let guest = Program::new(fs::read(std::env::var("SACCO_GUEST_ELF")?)?.into())?;
    let header = w.create_new_account_public(None).0;
    let segments: Vec<_> = guest
        .user_elf()?
        .chunks(96 * 1024)
        .map(|_| w.create_new_account_public(None).0)
        .collect();
    println!(
        "Deploying immutable local guest in {} segments",
        segments.len()
    );
    let deployment = sacco_ledger_local_client::private_bridge::Deployment::deploy(
        &w,
        header,
        &segments,
        guest.clone(),
        admin,
    )
    .await?;
    let id = deployment.id();
    let program = ProgramWithDependencies::new(guest, id, Default::default());
    let sacco = w.create_new_account_public(None).0;
    let treasury = w.create_new_account_public(None).0;
    let supervisor = PrivateKey::try_new([41; 32]).expect("fictional supervisor");
    let supervisor_id = AccountId::from(&PublicKey::new_from_private_key(&supervisor));
    let a = w.create_new_account_public(None).0;
    let b = w.create_new_account_public(None).0;
    for ix in [
        Instruction::RegisterSacco {
            name: "Fictional pilot".into(),
            registration_number: "TEST-001".into(),
            treasury,
        },
        Instruction::AddApprover { approver: a },
        Instruction::AddApprover { approver: b },
        Instruction::SetRequiredApprovals {
            required_approvals: 2,
        },
        Instruction::VerifySacco,
        Instruction::AddSupervisor {
            supervisor: supervisor_id,
        },
    ] {
        publish(&w, id, sacco, admin, ix).await?;
    }
    println!("Test SACCO and supervisory role submitted");
    let roster = private(&mut w)?;
    let book = private(&mut w)?;
    let mut identities = vec![];
    let mut entries = Vec::<Entry>::new();
    for n in 0..if grouped { 5u8 } else { 1 } {
        let member = private(&mut w)?;
        let applicant = private(&mut w)?;
        let identity = applicant.id();
        let member_id = member.id();
        let enrollment = roster::EnrollmentV1 {
            member,
            roster: roster.clone(),
            officer: None, // This fixture enrolls ordinary members only.
            identity,
            initialize: n == 0,
            previous: identities.clone(),
        };
        let enroll = Instruction::AddMember {
            private_v1: encode(&enrollment),
        };
        flow::review(
            root,
            "Admin",
            "Enroll private member",
            &encode(&(id, sacco, &enroll)),
        )?;
        let roles = [
            Role::PublicNoSign(sacco),
            Role::PrivateOwned(member_id),
            Role::Public(admin),
            Role::PrivateOwned(enrollment.roster.id()),
            Role::PublicNoSign(roster::anchor_id(id, sacco)),
        ];
        let (hash, _) = w
            .send_privacy_preserving_tx(
                roles
                    .into_iter()
                    .map(|r| r.select_program_shard(id))
                    .collect(),
                encode(&enroll),
                &program,
            )
            .await
            .context("private enrollment")?;
        let (_, height) = w.poll_transaction(hash).await?;
        w.sync_to_block(height).await?;
        let before: Member = decode(
            w.private_account_state(member_id)
                .context("new member")?
                .data
                .shard(id)
                .as_ref(),
        )?;
        ensure!(before.identity == identity && before.savings_balance == 0);
        println!("Private member enrolled with zero savings");
        let receipt = private(&mut w)?;
        let receipt_id = receipt.id();
        let anchor = register::anchor_id(id, sacco);
        let roles = [
            Role::PublicNoSign(sacco),
            Role::PrivateOwned(member_id),
            Role::PrivateOwned(receipt_id),
            Role::Public(admin),
            Role::PrivateOwned(book.id()),
            Role::PublicNoSign(anchor),
        ];
        let ctx = DepositContextV1 {
            accounts: [enrollment.member, receipt, book.clone()],
            enroll: n == 0,
            request_id: [7 + n; 32],
            provider: "MTN".into(),
            destination: "pilot".into(),
            expected: u64::from(n) + 1,
            history: entries.clone(),
        };
        let ix = Instruction::RecordDeposit {
            member: member_id,
            amount: 100_000,
            deposit_type: DepositType::Savings,
            reference: format!("{REF}-{n}"),
            private_v1: encode(&ctx),
        };
        flow::review(
            root,
            "Treasurer",
            "Record savings of UGX 100000",
            &encode(&(id, sacco, &ix)),
        )?;
        let (hash, _) = w
            .send_privacy_preserving_tx(
                roles
                    .into_iter()
                    .map(|r| r.select_program_shard(id))
                    .collect(),
                encode(&ix),
                &program,
            )
            .await
            .context("private deposit")?;
        let (tx, block) = w.poll_transaction(hash).await?;
        w.sync_to_block(block).await?;
        let LeeTransaction::PrivacyPreserving(tx) = tx else {
            bail!("unexpected public deposit")
        };
        let m = &tx.message;
        ensure!(
            m.public_actions
            .iter()
            .map(|a| a.account_id)
            .eq([sacco, admin, anchor])
            // LEZ v0.3.1 AccountManager pads to seven private actions.
            && m.private_actions.len() == 7
        );
        for account in &ctx.accounts {
            let expected = w
                .get_private_account_commitment(account.id())
                .context("private output")?;
            ensure!(
                m.private_actions
                    .iter()
                    .filter(|a| a.commitment == expected)
                    .count()
                    == 1
            );
        }
        let effects = m
            .public_actions
            .iter()
            .flat_map(|a| &a.effects)
            .map(|e| decode::<Effect>(&e.data))
            .collect::<Result<Vec<_>, _>>()?;
        ensure!(
            matches!(effects.as_slice(),[Effect::Sacco(SaccoEffect::RecordDeposit{recorder,enroll}),Effect::DepositAnchor{enroll:linked,..}] if *recorder==admin && *enroll==(n==0) && linked==enroll)
        );
        let public = w
            .get_account_view(ProgramShardSelector::new(sacco, id))
            .await?;
        let live: Sacco = decode(public.data.shard(id).as_ref())?;
        ensure!(
            live.total_deposits_savings == 0
                && live.member_ids.is_empty()
                && live.supervisory_committee.contains(&supervisor_id)
        );
        let after: Member = decode(
            w.private_account_state(member_id)
                .context("member")?
                .data
                .shard(id)
                .as_ref(),
        )?;
        let entry: Entry = decode(
            w.private_account_state(receipt_id)
                .context("receipt")?
                .data
                .shard(id)
                .as_ref(),
        )?;
        ensure!(
            after.savings_balance == 100_000
                && entry.request.payment.amount == 100_000
                && entry.request.payment.reference == format!("{REF}-{n}")
        );
        println!("Private savings and receipt match. Public savings still zero. Only SACCO, recorder and binding address visible as public accounts.");
        if grouped {
            identities.push(identity);
            entries.push(entry);
            if n == 4 {
                return grouped::verify(root, w, deployment, sacco, [admin, a], book, entries)
                    .await;
            }
            continue;
        }
        if std::env::var("SACCO_UI_PILOT").as_deref() == Ok("1")
            && std::env::var("SACCO_UI_READS").is_err()
        {
            flow::Flow {
                root,
                wallet: &mut w,
                program: &program,
                id,
                sacco,
                admin,
                officers: [a, b],
            }
            .run(&ctx, applicant, before.officer, entry.clone())
            .await?;
            return Ok(());
        }
        let commitment = w
            .get_private_account_commitment(receipt_id)
            .context("receipt commitment")?;
        let mut notes = m
            .private_actions
            .iter()
            .filter(|a| a.commitment == commitment);
        let head = Head::from_verified(notes.next().context("receipt action")?);
        ensure!(notes.next().is_none());
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|_| anyhow::anyhow!("randomness unavailable"))?;
        let tip = w.get_last_block_id().await?;
        ensure!(tip == block, "fresh run required after ledger advance");
        let grant = |tip| Grant {
            selection: Selection {
                program: id,
                sacco,
                member: member_id,
                account: receipt_id,
                kind: Kind::Deposit,
                supervisor: supervisor_id,
                current: head.clone(),
            },
            session: nonce,
            finalized: tip,
            action_block: block,
        };
        let balance_commitment = w
            .get_private_account_commitment(member_id)
            .context("balance")?;
        let balance_head = Head::from_verified(
            m.private_actions
                .iter()
                .find(|a| a.commitment == balance_commitment)
                .context("balance note")?,
        );
        let mut host = Host::attach(root, w).await?;
        use sacco_ledger_local_client::private_bridge::local_host::member::Enrollment;
        // Synthetic enrollment belongs only to this disposable network.
        let owner = PrivateKey::try_new([43; 32]).expect("test member");
        let enrollment = Enrollment {
            identity,
            signer: AccountId::from(&PublicKey::new_from_private_key(&owner)),
            session: nonce,
        };
        for case in 0..6 {
            if case < 2 {
                flow::review(
                    root,
                    "Member",
                    if case == 0 {
                        "Read my balances"
                    } else {
                        "Read my deposit"
                    },
                    &encode(&(id, sacco, member_id, receipt_id, nonce, case)),
                )?;
            }
            let mut ready = if case < 2 {
                flow::ready(host.socket(), 4)?
            } else {
                None
            };
            let mut scope = grant(host.checkpoint().await?);
            if case == 0 {
                scope.selection.kind = Kind::Member;
                scope.selection.account = member_id;
                scope.selection.current = balance_head.clone();
            }
            let mut child = None;
            let revoked = std::cell::Cell::new(false);
            let result = host
                .read_member(
                    scope,
                    |group, member| {
                        if revoked.get() || group != sacco || member != member_id {
                            return None;
                        }
                        let mut active = enrollment.clone();
                        if case == 4 {
                            active.identity = supervisor_id;
                        }
                        Some(active)
                    },
                    |socket, reference| {
                        let mut app = match ready.take() {
                            Some(app) => app,
                            None => Command::new(
                                std::env::var("SACCO_NATIVE_APP")
                                    .or_else(|_| std::env::var("SACCO_PILOT_APP"))?,
                            )
                            .env("SACCO_PRIVATE_SOCKET", socket)
                            .stdin(Stdio::piped())
                            .stdout(Stdio::piped())
                            .spawn()?,
                        };
                        let operation = if case == 5 { 1 } else { 4 };
                        writeln!(
                            app.stdin.take().context("member input")?,
                            "{operation} {reference}"
                        )?;
                        child = Some(app);
                        Ok(())
                    },
                    |message| {
                        revoked.set(case == 3);
                        let key = if case == 2 { &supervisor } else { &owner };
                        Some((
                            PublicKey::new_from_private_key(key),
                            Signature::new(key, &message),
                        ))
                    },
                )
                .await;
            if case == 4 {
                ensure!(child.is_none() && result.is_err());
                println!("Wrong member identity denied before delivery");
                continue;
            }
            let Some(app) = child else {
                result?;
                bail!("member delivery missing")
            };
            let out = app.wait_with_output()?;
            ensure!(out.status.success());
            let shown: serde_json::Value = serde_json::from_slice(&out.stdout)?;
            if case < 2 {
                result?;
                let expected = if case == 0 {
                    serde_json::json!({"kind":"balances","savings":"100000","shares":"0"})
                } else {
                    serde_json::json!({"kind":"deposit","category":"Savings","amount":"100000","confirmed":false})
                };
                ensure!(shown == expected);
                println!(
                    "Verified member read {}",
                    if case == 0 { "balances" } else { "receipt" }
                );
            } else {
                ensure!(
                    result.is_err()
                        && shown
                            == serde_json::json!({"status":"error","error":"Record unavailable"})
                );
                println!(
                    "Denied member read for {}",
                    match case {
                        2 => "wrong signer",
                        3 => "revoked login",
                        _ => "supervisor operation",
                    }
                );
            }
        }
        flow::review(
            root,
            "Supervisor",
            "Inspect authorized deposit",
            &encode(&(id, sacco, receipt_id, nonce)),
        )?;
        for case in 0..3 {
            let mut ready = if case == 0 {
                flow::ready(host.socket(), 1)?
            } else {
                None
            };
            let tip = host.checkpoint().await?;
            let mut child = None;
            let result = host
                .inspect(
                    grant(tip),
                    |socket, reference| {
                        let mut app = match ready.take() {
                            Some(app) => app,
                            None => Command::new(
                                std::env::var("SACCO_NATIVE_APP")
                                    .or_else(|_| std::env::var("SACCO_PILOT_APP"))?,
                            )
                            .env("SACCO_PRIVATE_SOCKET", socket)
                            .stdin(Stdio::piped())
                            .stdout(Stdio::piped())
                            .spawn()?,
                        };
                        writeln!(app.stdin.take().context("pilot input")?, "1 {reference}")?;
                        child = Some(app);
                        Ok(())
                    },
                    |message| {
                        let other = PrivateKey::try_new([42; 32]).expect("fictional outsider");
                        let key = if case == 1 { &other } else { &supervisor };
                        Some((
                            PublicKey::new_from_private_key(key),
                            Signature::new(key, &message),
                        ))
                    },
                    || (case != 2).then(|| grant(tip)),
                )
                .await;
            let Some(app) = child else {
                result?;
                bail!("no inspection request")
            };
            let out = app.wait_with_output()?;
            ensure!(out.status.success());
            let shown: serde_json::Value = serde_json::from_slice(&out.stdout)?;
            if case == 0 {
                result?;
                ensure!(
                    shown
                        == serde_json::json!({"kind":"deposit","category":"Savings","amount":"100000","confirmed":false})
                );
                println!("Supervisor sees only Savings, UGX 100000, unconfirmed");
            } else {
                ensure!(
                    result.is_err()
                        && shown
                            == serde_json::json!({"status":"error","error":"Record unavailable"})
                );
                println!(
                    "{} denied",
                    if case == 1 {
                        "Wrong signer"
                    } else {
                        "Revoked grant"
                    }
                );
            }
        }
        return Ok(());
    }
    bail!("incomplete pilot")
}

#[tokio::main]
async fn main() -> Result<()> {
    ensure!(std::env::var("RISC0_DEV_MODE").as_deref() == Ok("1"));
    let args: Vec<_> = std::env::args().collect();
    ensure!(args.len() == 3);
    let root = Path::new(&args[2]);
    ensure!(
        root.is_absolute()
            && root.starts_with(std::env::var("CARGO_TARGET_DIR")?)
            && root.file_name() == Some("host".as_ref())
    );
    match args[1].as_str() {
        "prepare" => prepare(root),
        "verify" => run(root, false).await,
        "grouped" => run(root, true).await,
        _ => bail!("unknown mode"),
    }
}
