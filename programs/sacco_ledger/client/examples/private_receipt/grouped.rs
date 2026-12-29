//! Synthetic two-role approvals. One local test wallet controls both keys.
use super::*;
use sacco_ledger_core::transition::register::{
    digest,
    savings::{
        checkpoint::approval::{Evidence, Participants},
        grouped::{slot, Private, Public, Request, KINDS},
    },
    Register,
};
use sacco_ledger_local_client::{
    private_bridge::{approval_message, listen, Deployment},
    savings_signatures::SavingsSignatures,
};

fn reserve(root: &Path, r: &Request) -> Result<()> {
    let mut f = File::create_new(root.join(if r.settle {
        "settle.intent"
    } else {
        "freeze.intent"
    }))?;
    f.write_all(&encode(r))?;
    f.sync_all()?;
    File::open(root)?.sync_all()?;
    Ok(())
}

fn state(w: &WalletCore, r: &Request) -> Result<Vec<u8>> {
    Ok(w.private_account_state(r.register.id())
        .context("missing register")?
        .data
        .shard(r.program)
        .to_vec())
}

async fn public(w: &WalletCore, r: &Request, account: AccountId) -> Result<Vec<u8>> {
    let acc = w
        .get_account_view(ProgramShardSelector::new(account, r.program))
        .await?;
    Ok(acc.data.shard(r.program).to_vec())
}

async fn submit(
    root: &Path,
    w: &WalletCore,
    d: &Deployment,
    r: &Request,
    retry: bool,
) -> Result<()> {
    let sign = |id, role| -> Result<_> {
        let key = w
            .get_account_public_signing_key(id)
            .context("missing test role")?;
        Ok((
            PublicKey::new_from_private_key(key),
            Signature::new(key, &approval_message(r, role)),
        ))
    };
    if !retry {
        let label = if r.settle {
            "Settle approved savings group"
        } else {
            "Freeze savings period"
        };
        flow::review(root, "OfficerA", label, &approval_message(r, false))?;
        flow::review(root, "OfficerB", label, &approval_message(r, true))?;
    }
    let approvals = SavingsSignatures {
        preparer: sign(r.people.preparer, false)?,
        reviewer: sign(r.people.reviewer, true)?,
    };
    let report = d.report(r.clone(), &approvals)?;
    let dir = root.join(if retry {
        "retry"
    } else if r.settle {
        "publish"
    } else {
        "freeze"
    });
    let listener = listen(&dir)?;
    let mut app = Command::new(std::env::var("SACCO_PILOT_APP")?)
        .env("SACCO_PRIVATE_SOCKET", dir.join("wallet.sock"))
        .stdin(Stdio::piped())
        .stdout(if r.settle && !retry {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .spawn()?;
    writeln!(
        app.stdin.take().context("app input")?,
        "{} {}",
        if r.settle { 3 } else { 2 },
        report.reference()
    )?;
    let mut duplicate = false;
    let result = report
        .serve(listener.accept()?.0, w, |intent| {
            match reserve(root, intent) {
                Ok(()) => true,
                Err(e) => {
                    duplicate = e
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists);
                    false
                }
            }
        })
        .await;
    let output = app.wait_with_output()?;
    ensure!(output.status.success());
    if retry {
        ensure!(duplicate && result.is_err());
        ensure!(
            serde_json::from_slice::<serde_json::Value>(&output.stdout)?["status"] == "unknown"
        );
    } else {
        result?;
        if !r.settle {
            ensure!(
                serde_json::from_slice::<serde_json::Value>(&output.stdout)?["status"] == "pending"
            );
        }
    }
    Ok(())
}

pub(super) async fn verify(
    root: &Path,
    mut w: WalletCore,
    d: Deployment,
    sacco: AccountId,
    [preparer, reviewer]: [AccountId; 2],
    register: PrivateAccount,
    deposits: Vec<Entry>,
) -> Result<()> {
    let account = w
        .get_account_view(ProgramShardSelector::new(sacco, d.id()))
        .await?;
    let live: Sacco = decode(account.data.shard(d.id()).as_ref())?;
    let network = digest(&encode(&(d.id(), sacco)));
    let mut salt = [0; 32];
    getrandom::fill(&mut salt).map_err(|_| anyhow::anyhow!("salt unavailable"))?;
    let mut r = Request {
        program: d.id(),
        register,
        private: Private {
            book: Register::new(sacco),
            through: [0; 4],
            numbers: [0; 4],
            frozen: None,
        },
        public: Public {
            sacco: live,
            numbers: [0; 4],
            month: "2027-01".into(),
            network,
        },
        people: Participants { preparer, reviewer },
        evidence: Evidence {
            network,
            policy: 1,
            reconciled_statements: digest(&encode(&deposits)),
            disclosure_review: digest(b"fictional equal savings"),
            statements_matched: true,
            safe_to_disclose: true,
            distinct_people_verified: true,
            unresolved_disputes: false,
            salt,
        },
        deposits,
        disbursements: vec![],
        repayments: vec![],
        cleared: [true, false, false, false],
        settle: false,
    };
    let target = slot(r.program, sacco, KINDS[0], 1);
    for settle in [false, true] {
        r.settle = settle;
        let (advance, expected) = r
            .clone()
            .ledger_review()
            .map_err(|e| anyhow::anyhow!("review: {e:?}"))?;
        let next = advance.apply(&state(&w, &r)?);
        w.store_persistent_data()?;
        submit(root, &w, &d, &r, false).await?;
        if settle {
            println!("Settlement reply discarded. Reloading wallet and reserved request.");
            drop(w);
            w = WalletCore::new_update_chain(
                root.join("wallet_config.json"),
                root.join("pilot.storage"),
                None,
            )?;
            let recovered: Request = decode(&fs::read(root.join("settle.intent"))?)?;
            ensure!(encode(&recovered) == encode(&r));
            r = recovered;
        }
        for _ in 0..60 {
            let tip = w.get_last_block_id().await?;
            w.sync_to_block(tip).await?;
            if state(&w, &r)? == next {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        ensure!(state(&w, &r)? == next, "private position not confirmed");
        ensure!(
            public(&w, &r, sacco).await? == encode(&expected.public.sacco),
            "public SACCO mismatch"
        );
        let data = public(&w, &r, target).await?;
        if !settle {
            ensure!(data.is_empty() && expected.public.sacco.total_deposits_savings == 0);
            println!("Freeze confirmed. Public increase zero.");
        } else {
            let report = expected.reports[0]
                .as_ref()
                .context("missing savings report")?;
            ensure!(
                data == encode(report)
                    && report.increase == 500_000
                    && report.closing == 500_000
                    && report.number == 1
            );
            ensure!(expected.private.through == [5, 0, 0, 0]);
            submit(root, &w, &d, &r, true).await?;
            ensure!(public(&w, &r, target).await? == data);
            ensure!(public(&w, &r, slot(r.program, sacco, KINDS[0], 2))
                .await?
                .is_empty());
            println!("Recovered savings report 1: UGX 500000. Duplicate submission refused before broadcast. No second report.");
        }
        r.private = expected.private;
    }
    Ok(())
}
