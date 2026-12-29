//! Local test only. No RPC, production program, wallet or member data.
use super::*;
#[path = "mixed/quiet.rs"]
mod quiet;
use lee::{
    execute_and_prove,
    privacy_preserving_transaction::{circuit::ProgramWithDependencies, Message, WitnessSet},
    program::Program,
    Account, PrivacyPreservingTransaction, ProgramShardSelector, ProvingInput, V03State,
};
use nssa_core::{
    encryption::ViewingPublicKey, AuthorizationSecretKey, Commitment, EncryptedAccountData,
    EncryptionScheme, Identifier, Nullifier, NullifierPublicKey, NullifierSecretKey,
    NullifierWitness, PrivateWitness, SharedSecretKey, WitnessKind,
};
use sacco_ledger_core::transition::register::{
    digest,
    savings::checkpoint::approval::{
        approved_successor,
        publication::{report_id, Release},
    },
    PrivateAccount, RepaymentEntry,
};

fn reject(mut state: V03State, tx: &PrivacyPreservingTransaction) {
    let before = state.clone();
    assert!(state
        .transition_from_privacy_preserving_transaction(tx, 1, 0)
        .is_err());
    assert!(state == before, "a rejected transaction changed LEZ state");
}

pub(super) fn public_matches(
    out: &nssa_core::PrivacyPreservingCircuitOutput,
    expected: &[(AccountId, Option<Vec<u8>>)],
    program: AccountId,
    parties: [AccountId; 2],
) -> bool {
    out.private_actions.len() == 1
        && out.public_actions.len() == expected.len()
        && out
            .public_actions
            .iter()
            .zip(expected)
            .all(|(a, (id, data))| {
                a.account_id == *id
                    && a.is_authorized == parties.contains(id)
                    && a.effects.len() == usize::from(data.is_some())
                    && a.effects.iter().all(|e| {
                        e.program_account_id == program
                            && e.shard_program_account_id == program
                            && Some(&e.data) == data.as_ref()
                    })
            })
}

fn private_result(
    action: &nssa_core::PrivateAction,
    host: &Host,
    report: &Report,
    head: Head,
) -> Result<Account, Error> {
    private_position(action, host, head, report.next_report, report.version)
}

fn private_position(
    action: &nssa_core::PrivateAction,
    host: &Host,
    head: Head,
    number: u64,
    settled_version: u64,
) -> Result<Account, Error> {
    let note = &action.encrypted_post_state;
    let secret =
        SharedSecretKey::decapsulate(&note.epk, &[9; 32], &[1; 32]).ok_or(Error::InvalidBinding)?;
    let account = EncryptionScheme::decrypt(&note.ciphertext, &secret, &action.nullifier)
        .ok_or(Error::InvalidBinding)?
        .1;
    if Commitment::new(&host.scope.register, &account) != action.commitment
        || account.data.shard(host.scope.program).as_ref()
            != encode(&(&host.book, head, number, settled_version))
    {
        return Err(Error::InvalidCheckpoint);
    }
    Ok(account)
}

// A saved request alone is never evidence of settlement. Check the current
// public position as well as the write-once slot: historical leaves remain
// in the commitment tree even after a later transaction spends them.
fn resume(
    state: &V03State,
    host: &mut Host,
    report: &Report,
    rows: &[Entry],
    tx: &PrivacyPreservingTransaction,
    backup: &[u8],
    next_month: &str,
) -> Result<Account, Error> {
    let Scope {
        program,
        sacco,
        register,
    } = host.scope;
    let number = report.next_report;
    let release = Release {
        sacco,
        number,
        previous: (number > 1).then(|| report_id(program, sacco, number - 1)),
        month: report.month.clone(),
        policy: report.evidence.policy,
        increase: report.increase,
        closing: report.closing,
        approval: report.binding(),
    };
    let read = |id| {
        state
            .get_account_by_id(id)
            .data
            .shard(program)
            .as_ref()
            .to_vec()
    };
    let mut public = host.public.clone();
    public.total_deposits_savings = report.closing;
    if read(report_id(program, sacco, number)) != encode(&release)
        || read(sacco) != encode(&(public, number, next_month, report.evidence.network))
        || read(anchor_id(program, sacco)) != commitment(sacco, register)
    {
        return Err(Error::InvalidOpening);
    }
    let [action] = tx.message.private_actions.as_slice() else {
        return Err(Error::InvalidBinding);
    };
    let head = digest(backup);
    let account = private_result(action, host, report, head)?;
    if state.get_proof_for_commitment(&action.commitment).is_none() {
        return Err(Error::InvalidCheckpoint);
    }
    if host.report == number {
        if host.head != head || host.record != backup {
            return Err(Error::InvalidCheckpoint);
        }
    } else if approved_successor(host, report, rows, &[])?.bytes() != backup {
        return Err(Error::InvalidCheckpoint);
    }
    // Only reconcile the local journal. No submission or ledger mutation.
    sacco_ledger_core::transition::register::savings::checkpoint::approval::publication::publish(
        host,
        report,
        rows,
        &[],
    )?;
    Ok(account)
}

#[test]
#[ignore = "requires development prover and isolated PROBE guest"]
fn mixed_grouped_savings() {
    assert_eq!(std::env::var("RISC0_DEV_MODE").as_deref(), Ok("1"));
    let elf = std::fs::read(std::env::var_os("PROBE").expect("probe path")).expect("read probe");
    let guest = Program::new(elf.into()).expect("program");
    let program = AccountId::from_builtin_program(guest.id());
    let ask = AuthorizationSecretKey([9; 32]);
    let nsk = NullifierSecretKey::from(&ask);
    let keys = PrivateAccount {
        nullifier: NullifierPublicKey::from(&nsk),
        viewing: ViewingPublicKey::from_seed(&[9; 32], &[1; 32]),
        identifier: Identifier::new([9; 32]),
    };
    let register = keys.id();
    let mut host = initial();
    let sacco = host.scope.sacco;
    host.scope = Scope {
        program,
        sacco,
        register,
    };
    let start = Record::from_finalized(host.scope, 0, None, 0, host.book.clone()).expect("fresh");
    host.head = start.head();
    host.record = start.bytes().to_vec();
    let mut rows = vec![];
    group(&mut host, &mut rows);
    let version = freeze(&mut host, signer(2), &rows, &[]).expect("freeze");
    let report = preview(&host, people(), version, &rows, &[]).expect("review");
    host.approvals = Some(signatures(&report));
    approve(&mut host, &report, &rows, &[]).expect("signed review");
    add(
        &mut host,
        &mut rows,
        DepositType::Savings,
        signer(2),
        70_000,
    );
    confirm_approval(&host, &report, &rows, &[]).expect("check signatures against live history");
    let successor = approved_successor(&host, &report, &rows, &[]).expect("private successor");
    let mut forged = report.clone();
    forged.increase += 1;
    assert!(approved_successor(&host, &forged, &rows, &[]).is_err());
    assert!(approved_successor(&host, &report, &rows[..5], &[]).is_err());

    let anchor = anchor_id(program, sacco);
    let slot = report_id(program, sacco, 1);
    let binding = commitment(sacco, register);
    let opening = encode(&(&host.public, 0u64, host.month, report.evidence.network));
    let account =
        |bytes: Vec<u8>| Account::default().with_shard(program, bytes.try_into().expect("shard"));
    let private = account(encode(&(&host.book, host.head, 0u64, 0u64)));
    let leaf = Commitment::new(&register, &private);
    let state = V03State::new()
        .with_programs([guest.clone()])
        .with_public_accounts([
            (anchor, account(binding.to_vec())),
            (sacco, account(opening.clone())),
        ])
        .with_private_accounts([(leaf, Nullifier::for_account_initialization(&register))]);
    let witness = PrivateWitness {
        vpk: keys.viewing.clone(),
        identifier: keys.identifier,
        random_seed: [11; 32],
        kind: WitnessKind::Regular { ask: Some(ask) },
        nullifier: NullifierWitness::Update {
            account: private,
            nsk,
            view_tag: EncryptedAccountData::compute_view_tag(&keys.nullifier, &keys.viewing),
            membership_proof: state
                .get_proof_for_commitment(&leaf)
                .expect("private membership"),
        },
    };
    let parties = [signer(2), signer(3)];
    let selectors = [register, anchor, sacco, slot, parties[0], parties[1]]
        .map(|a| ProgramShardSelector::new(a, program));
    let instruction_data = encode(&(
        keys.clone(),
        &host.book,
        &host.record,
        &host.public,
        (0u64, host.month, report.evidence.network, Some(&report)),
        &rows,
        Vec::<RepaymentEntry>::new(),
        0u64,
        None::<(Register, Vec<u8>, u64)>,
    ));
    let mut input = ProvingInput {
        shard_selectors: selectors.to_vec(),
        signers: parties.into_iter().collect(),
        private_witnesses: vec![witness],
        instruction_data,
        ciphertext_padding: Some(512),
        ..Default::default()
    };
    // Deliberately bypass client routing, in memory only with fictional data.
    let nonces = parties.map(|a| state.get_account_by_id(a).nonce);
    let ordinary = lee::public_transaction::Message::new_preserialized(
        program,
        selectors.to_vec(),
        nonces.to_vec(),
        input.instruction_data.clone(),
        None,
    );
    let public_signatures =
        lee::public_transaction::WitnessSet::for_message(&ordinary, &[&key(2), &key(3)]);
    let mut bypass = state.clone();
    let public_call = lee::PublicTransaction::new(ordinary, public_signatures);
    assert!(bypass
        .transition_from_public_transaction(&public_call, 1, 0)
        .is_err());
    assert!(bypass == state);
    let programs = ProgramWithDependencies::new(guest, program, Default::default());
    let routed = |i: &ProvingInput| {
        i.shard_selectors == selectors
            && i.signers.len() == 2
            && parties.iter().all(|p| i.signers.contains(p))
            && matches!(i.private_witnesses.as_slice(),[w] if w.account_id()==register
            && matches!(w.kind,WitnessKind::Regular{ask:Some(_)})
            && matches!(w.nullifier,NullifierWitness::Update{..}))
    };
    let mut only = input.private_witnesses.pop().expect("private input");
    assert!(!routed(&input));
    only.identifier = Identifier::new([8; 32]);
    input.private_witnesses.push(only);
    assert!(!routed(&input));
    input.private_witnesses[0].identifier = Identifier::new([9; 32]);
    assert!(routed(&input));
    let (mut output, proof) = execute_and_prove(input, &programs).expect("mixed proof");
    let release = Release {
        sacco,
        number: 1,
        previous: None,
        month: host.month.into(),
        policy: 1,
        increase: 500_000,
        closing: 500_000,
        approval: report.binding(),
    };
    // Compare all public action bytes to a separately prepared allowlist before signing.
    let expected = [
        (anchor, Some(encode(&(1u8, binding.to_vec())))),
        (
            sacco,
            Some(encode(&(
                2u8,
                encode(&(digest(&opening), 500_000u128, 500_000u128)),
            ))),
        ),
        (slot, Some(encode(&(3u8, encode(&release))))),
        (parties[0], None),
        (parties[1], None),
    ];
    let allowed = |out: &nssa_core::PrivacyPreservingCircuitOutput| {
        public_matches(out, &expected, program, parties)
    };
    assert!(allowed(&output));
    output.public_actions[0].effects[0].data.push(1);
    assert!(!allowed(&output));
    output.public_actions[0].effects[0].data.pop();
    assert!(allowed(&output));
    let action = &output.private_actions[0];
    let updated =
        private_result(action, &host, &report, successor.head()).expect("November output");
    let post = Commitment::new(&register, &updated);
    assert_eq!(post, action.commitment);
    let message = Message::from_circuit_output(nonces.to_vec(), output);
    let november_signatures = WitnessSet::for_message(&message, proof, &[&key(2), &key(3)]);
    let tx = PrivacyPreservingTransaction::new(message, november_signatures);
    let mut unsigned = tx.clone();
    let (mut sigs, proof) = unsigned.witness_set.into_raw_parts();
    sigs.pop();
    unsigned.witness_set = WitnessSet::from_raw_parts(sigs, proof);
    reject(state.clone(), &unsigned);
    let mut altered = tx.clone();
    altered.message.public_actions[1].effects[0].data.push(0);
    reject(state.clone(), &altered);
    reject(
        state
            .clone()
            .with_public_accounts([(anchor, account(vec![0; 32]))]),
        &tx,
    );
    reject(
        state
            .clone()
            .with_public_accounts([(slot, account(vec![1]))]),
        &tx,
    );
    let mut changed = host.public.clone();
    changed.total_deposits_savings = 1;
    reject(
        state.clone().with_public_accounts([(
            sacco,
            account(encode(&(
                changed,
                0u64,
                host.month,
                report.evidence.network,
            ))),
        )]),
        &tx,
    );
    let mut revoked = host.public.clone();
    revoked.approvers.retain(|id| *id != signer(3));
    reject(
        state.clone().with_public_accounts([(
            sacco,
            account(encode(&(
                revoked,
                0u64,
                host.month,
                report.evidence.network,
            ))),
        )]),
        &tx,
    );
    // The device keeps its signed request and protected checkpoint copy.
    // A missing reply is not permission to advance either local counter.
    host.journal =
        Some(Journal::activate(host.scope, report.evidence.network, 0, None, 0).expect("opening"));
    assert!(resume(
        &state,
        &mut host,
        &report,
        &rows,
        &tx,
        successor.bytes(),
        "2026-12"
    )
    .is_err());
    assert_eq!(host.report, 0);
    let mut settled = state;
    settled
        .transition_from_privacy_preserving_transaction(&tx, 1, 0)
        .expect("settlement");
    assert!(settled.get_proof_for_commitment(&post).is_some());
    let read = |id| {
        settled
            .get_account_by_id(id)
            .data
            .shard(program)
            .as_ref()
            .to_vec()
    };
    assert_eq!(read(slot), encode(&release));
    assert_eq!(read(anchor), binding);
    let saved_tx = encode(&tx);
    let restored = decode(&saved_tx).expect("restore signed transaction");
    let november = resume(
        &settled,
        &mut host,
        &report,
        &rows,
        &restored,
        successor.bytes(),
        "2026-12",
    )
    .expect("recover November without resubmitting");
    assert!(november == updated);
    assert_eq!(host.head, successor.head());
    assert_eq!(
        read(sacco),
        encode(&(&host.public, 1u64, "2026-12", report.evidence.network))
    );
    reject(settled.clone(), &tx);
    let previous = (host.book.clone(), host.record.clone(), rows.len() as u64);
    host.month = "2026-12";
    host.evidence.as_mut().expect("new review").salt = [12; 32];
    group(&mut host, &mut rows);
    let next = freeze(&mut host, signer(2), &rows, &[]).expect("next review");
    let preview = preview(&host, people(), next, &rows, &[]).expect("carry late receipt");
    assert_eq!((preview.opening, preview.increase), (500_000, 570_000));
    host.approvals = Some(signatures(&preview));
    approve(&mut host, &preview, &rows, &[]).expect("December approval");
    confirm_approval(&host, &preview, &rows, &[]).expect("verify December signers");
    let december = approved_successor(&host, &preview, &rows, &[]).expect("December checkpoint");
    let second = report_id(program, sacco, 2);
    let december_selectors = [register, anchor, sacco, second, parties[0], parties[1]]
        .map(|a| ProgramShardSelector::new(a, program));
    let expected = Release {
        sacco,
        number: 2,
        previous: Some(slot),
        month: host.month.into(),
        policy: 1,
        increase: 570_000,
        closing: 1_070_000,
        approval: preview.binding(),
    };
    let expected_opening = digest(&read(sacco));
    let prepare = |seed: u8, history: &[Entry], prior: &(Register, Vec<u8>, u64)| {
        let ask = AuthorizationSecretKey([9; 32]);
        let nsk = NullifierSecretKey::from(&ask);
        let w = PrivateWitness {
            vpk: keys.viewing.clone(),
            identifier: keys.identifier,
            random_seed: [seed; 32],
            kind: WitnessKind::Regular { ask: Some(ask) },
            nullifier: NullifierWitness::Update {
                account: november.clone(),
                nsk,
                view_tag: EncryptedAccountData::compute_view_tag(&keys.nullifier, &keys.viewing),
                membership_proof: settled
                    .get_proof_for_commitment(&post)
                    .expect("November leaf"),
            },
        };
        assert_eq!(w.account_id(), register);
        let input = ProvingInput {
            shard_selectors: december_selectors.to_vec(),
            signers: parties.into_iter().collect(),
            private_witnesses: vec![w],
            ciphertext_padding: Some(512),
            instruction_data: encode(&(
                &keys,
                &host.book,
                &host.record,
                &host.public,
                (1u64, host.month, preview.evidence.network, Some(&preview)),
                history,
                Vec::<RepaymentEntry>::new(),
                version,
                Some(prior),
            )),
            ..Default::default()
        };
        let (out, proof) = execute_and_prove(input, &programs).ok()?;
        let permitted = [
            (anchor, Some(encode(&(1u8, binding.to_vec())))),
            (
                sacco,
                Some(encode(&(
                    2u8,
                    encode(&(expected_opening, 570_000u128, 1_070_000u128)),
                ))),
            ),
            (second, Some(encode(&(3u8, encode(&expected))))),
            (parties[0], None),
            (parties[1], None),
        ];
        assert!(public_matches(&out, &permitted, program, parties));
        private_result(&out.private_actions[0], &host, &preview, december.head())
            .expect("December output");
        let nonces = parties.map(|a| settled.get_account_by_id(a).nonce);
        let message = Message::from_circuit_output(nonces.to_vec(), out);
        let signatures = WitnessSet::for_message(&message, proof, &[&key(2), &key(3)]);
        Some(PrivacyPreservingTransaction::new(message, signatures))
    };
    let mut incomplete = rows.clone();
    incomplete.remove(5); // November's late payment
    assert!(prepare(14, &incomplete, &previous).is_none());
    let mut duplicate = rows.clone();
    duplicate.insert(6, rows[5].clone());
    assert!(prepare(15, &duplicate, &previous).is_none());
    let stale = (previous.0.clone(), start.bytes().to_vec(), previous.2);
    assert!(prepare(16, &rows, &stale).is_none());
    let a = prepare(12, &rows, &previous).expect("device A");
    let b = prepare(13, &rows, &previous).expect("device B");
    assert!(a.hash() != b.hash());
    // Two possible arrival orders from the very same November state.
    let mut alternate = settled.clone();
    alternate
        .transition_from_privacy_preserving_transaction(&b, 2, 0)
        .expect("B first");
    reject(alternate, &a);
    settled
        .transition_from_privacy_preserving_transaction(&a, 2, 0)
        .expect("A first");
    reject(settled.clone(), &b);
    reject(settled.clone(), &a);
    // Even new signer counters cannot spend the same November private input twice.
    let mut fresh = b.clone();
    fresh.message.nonces = parties
        .map(|id| settled.get_account_by_id(id).nonce)
        .to_vec();
    assert_ne!(fresh.message.nonces, b.message.nonces);
    let (_, proof) = fresh.witness_set.into_raw_parts();
    fresh.witness_set = WitnessSet::for_message(&fresh.message, proof, &[&key(2), &key(3)]);
    reject(settled.clone(), &fresh);
    assert!(resume(
        &settled,
        &mut host,
        &report,
        &rows,
        &tx,
        successor.bytes(),
        "2026-12"
    )
    .is_err());
    assert!(resume(
        &settled,
        &mut host,
        &preview,
        &rows,
        &a,
        successor.bytes(),
        "2027-01"
    )
    .is_err());
    assert_eq!(host.report, 1);
    assert_eq!(host.public.total_deposits_savings, 500_000);
    let saved = encode(&a);
    let restored = decode(&saved).expect("restore December transaction");
    for _ in 0..2 {
        resume(
            &settled,
            &mut host,
            &preview,
            &rows,
            &restored,
            december.bytes(),
            "2027-01",
        )
        .expect("recover December once, retry without another increase");
        assert_eq!(
            (host.report, host.public.total_deposits_savings),
            (2, 1_070_000)
        );
        assert_eq!(host.head, december.head());
        assert!(recover(&host, signer(2), &rows, &[])
            .expect("consistent checkpoint")
            .active_version
            .is_none());
    }
    assert_eq!(
        settled.get_account_by_id(slot).data.shard(program).as_ref(),
        encode(&release)
    );
    assert_eq!(
        settled
            .get_account_by_id(second)
            .data
            .shard(program)
            .as_ref(),
        encode(&expected)
    );
    let prior = private_result(
        &restored.message.private_actions[0],
        &host,
        &preview,
        december.head(),
    )
    .expect("December private output");
    quiet::exercise(host, rows, settled, prior, &programs, &keys);
}
