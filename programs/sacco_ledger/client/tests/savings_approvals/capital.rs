//! Fictional accounts only. No wallet, network or token transfers.
use super::*;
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
use sacco_ledger_core::transition::register::savings::grouped::KINDS;
use sacco_ledger_core::transition::register::{
    digest,
    savings::grouped::{slot, Outcome, Private, Public, Request as Batch},
    PrivateAccount,
};
use DepositType::{Savings, ShareCapital};

fn fixture(program: AccountId) -> Batch {
    let host = initial();
    let mut public = host.public;
    public.total_expenses = 77;
    Batch {
        program,
        register: PrivateAccount {
            nullifier: NullifierPublicKey::from(&NullifierSecretKey::from(
                &AuthorizationSecretKey([9; 32]),
            )),
            viewing: ViewingPublicKey::from_seed(&[9; 32], &[1; 32]),
            identifier: Identifier::new([9; 32]),
        },
        public: Public {
            sacco: public,
            numbers: [0; 4],
            month: "2027-01".into(),
            network: [1; 32],
        },
        private: Private {
            book: host.book,
            through: [0; 4],
            numbers: [0; 4],
            frozen: None,
        },
        deposits: vec![],
        disbursements: vec![],
        repayments: vec![],
        people: people(),
        evidence: host.evidence.expect("review"),
        cleared: [true; 4],
        settle: false,
    }
}

fn pay(batch: &mut Batch, kind: DepositType, amount: u128, member: u8) {
    let n = u8::try_from(batch.deposits.len()).expect("pilot");
    let category_number = 1 + batch
        .deposits
        .iter()
        .filter(|r| r.request.payment.deposit_type == kind)
        .count() as u64;
    let request = Request {
        id: [n + 20; 32],
        provider: "MTN".into(),
        destination: "COOP".into(),
        receipt: id(n + 40),
        payment: Deposit {
            sacco_id: batch.sacco(),
            member_id: id(member),
            amount,
            deposit_type: kind,
            reference: format!("PRIVATE-{n}"),
            recorded_by: signer(2),
            confirmed_by_member: false,
        },
    };
    batch.deposits.push(Entry {
        request,
        category_number,
    });
}

fn five(batch: &mut Batch, kind: DepositType) {
    for (member, amount) in [
        (80, 100_000),
        (81, 120_000),
        (82, 80_000),
        (83, 110_000),
        (84, 90_000),
    ] {
        pay(batch, kind, amount, member);
    }
}

fn frozen(mut batch: Batch) -> Batch {
    let out = batch.evaluate().expect("freeze");
    assert!(out.public == batch.public && out.reports.iter().all(Option::is_none));
    batch.private = out.private;
    batch.settle = true;
    batch
}

#[test]
fn late_shares_wait_for_the_next_approved_group() {
    let mut b = fixture(id(1));
    five(&mut b, ShareCapital);
    let mut b = frozen(b);
    pay(&mut b, ShareCapital, 100_000, 80);
    let first = b.evaluate().expect("settle frozen shares");
    assert_eq!(first.private.through, [0, 5, 0, 0]);
    assert_eq!(first.public.sacco.total_deposits_share_capital, 500_000);
    b.private = first.private;
    b.public = first.public;
    b.settle = false;
    b.evidence.salt = [42; 32];
    let mut missing = b.clone();
    missing.deposits.pop();
    assert!(missing.evaluate().is_err());
    for (member, amount) in [(81, 120_000), (82, 80_000), (83, 110_000), (84, 90_000)] {
        pay(&mut b, ShareCapital, amount, member);
    }
    let second = frozen(b).evaluate().expect("include late shares once");
    assert_eq!(second.private.through, [0, 10, 0, 0]);
    assert_eq!(second.public.sacco.total_deposits_share_capital, 1_000_000);
    assert_eq!(second.public.numbers, [0, 2, 0, 0]);
}

#[test]
fn shares_need_distinct_members_and_combined_cap() {
    for (members, amounts, pass) in [
        ([1, 1, 1, 1, 1], [20, 20, 20, 20, 20], false),
        ([1, 2, 3, 4, 4], [20, 20, 20, 20, 20], false),
        ([1, 2, 3, 4, 5], [40, 15, 15, 15, 15], true),
        ([1, 2, 3, 4, 5], [41, 14, 15, 15, 15], false),
    ] {
        let mut b = fixture(id(1));
        for (m, a) in members.into_iter().zip(amounts) {
            pay(&mut b, ShareCapital, a, m);
        }
        assert_eq!(
            frozen(b).evaluate().expect("review").reports[1].is_some(),
            pass
        );
    }
    let mut b = fixture(id(1));
    for (m, a) in [(1, 21), (2, 14), (3, 15), (4, 15), (5, 15), (1, 20)] {
        pay(&mut b, ShareCapital, a, m);
    }
    assert!(frozen(b).evaluate().expect("hold").reports[1].is_none());
}

#[test]
fn shared_history_and_evidence_fail_closed() {
    let mut b = fixture(id(1));
    five(&mut b, Savings);
    five(&mut b, ShareCapital);
    let mut duplicate = b.clone();
    duplicate.deposits[5].request.payment.reference =
        duplicate.deposits[0].request.payment.reference.clone();
    assert!(duplicate.evaluate().is_err());
    let mut conflict = b.clone();
    conflict.deposits[6].request.payment.recorded_by = signer(3);
    assert!(conflict.evaluate().is_err());
    let mut unsafe_pair = b.clone();
    unsafe_pair.evidence.safe_to_disclose = false;
    let held = frozen(unsafe_pair).evaluate().expect("hold both");
    assert!(held.reports.iter().all(Option::is_none));
    assert_eq!(held.private.through, [0; 4]);
    let mut restricted = b.clone();
    restricted.cleared[0] = false;
    let held = frozen(restricted).evaluate().expect("shares only");
    assert_eq!(held.private.through, [0, 5, 0, 0]);
    let mut disputed = b.clone();
    disputed.evidence.unresolved_disputes = true;
    assert!(disputed.evaluate().is_err());
    let b = frozen(b);
    let mut confirmed = b.clone();
    confirmed.deposits[6].request.payment.confirmed_by_member = true;
    assert_eq!(
        confirmed
            .evaluate()
            .expect("original acceptance")
            .public
            .sacco
            .total_deposits_share_capital,
        500_000
    );
    let mut changed = b.clone();
    changed.deposits.remove(3);
    assert!(changed.evaluate().is_err());
    let mut changed = b.clone();
    changed.deposits[5].request.payment.deposit_type = Savings;
    assert!(changed.evaluate().is_err());
    let mut changed = b.clone();
    changed.cleared[1] = false;
    assert!(changed.evaluate().is_err());
    let mut changed = b.clone();
    changed.public.sacco.total_deposits_share_capital = 1;
    assert!(changed.evaluate().is_err());
    let mut overflow = fixture(id(1));
    pay(&mut overflow, ShareCapital, u128::MAX, 80);
    pay(&mut overflow, ShareCapital, 1, 81);
    assert!(matches!(overflow.evaluate(), Err(Error::Overflow)));
}

fn account(program: AccountId, bytes: Vec<u8>) -> Account {
    Account::default().with_shard(program, bytes.try_into().expect("shard"))
}

fn rejected(mut state: V03State, tx: &PrivacyPreservingTransaction) {
    let before = state.clone();
    assert!(state
        .transition_from_privacy_preserving_transaction(tx, 1, 0)
        .is_err());
    assert!(state == before, "partial write");
}

// Use the normal payment transitions to seed the real register. The reporting
// instruction must never accept additions supplied only by the reporting host.
fn accepted_register(b: &Batch) -> Vec<u8> {
    use sacco_ledger_core::transition::register::{accept, record_disbursement, record_repayment};
    let mut bytes = Vec::new();
    for (i, d) in b.deposits.iter().enumerate() {
        bytes = accept(&bytes, d.clone(), &b.deposits[..i], i == 0).expect("deposit");
    }
    for (i, d) in b.disbursements.iter().enumerate() {
        bytes = record_disbursement(&bytes, d, &b.disbursements[..i], false).expect("disbursement");
    }
    for (i, r) in b.repayments.iter().enumerate() {
        bytes = record_repayment(&bytes, r, &b.repayments[..i], &b.deposits).expect("repayment");
    }
    bytes
}

struct Pilot {
    main_ledger: bool,
    programs: ProgramWithDependencies,
    state: V03State,
    private: Account,
    batch: Batch,
    seed: u8,
}

impl Pilot {
    fn new() -> Self {
        Self::setup(false)
    }

    fn setup(main_ledger: bool) -> Self {
        assert_eq!(std::env::var("RISC0_DEV_MODE").as_deref(), Ok("1"));
        let elf = std::fs::read(
            std::env::var_os(if main_ledger {
                "SACCO_GUEST_ELF"
            } else {
                "CAPITAL_PROBE"
            })
            .expect("test guest"),
        )
        .expect("ELF");
        let guest = Program::new(elf.into()).expect("program");
        let program = AccountId::from_builtin_program(guest.id());
        let mut batch = if main_ledger {
            loans::all_categories()
        } else {
            fixture(program)
        };
        batch.program = program;
        let sacco = batch.sacco();
        let register = batch.register.id();
        let private = account(
            program,
            if main_ledger {
                accepted_register(&batch)
            } else {
                encode(&batch.private)
            },
        );
        let state = V03State::new()
            .with_programs([guest.clone()])
            .with_public_accounts([
                (
                    anchor_id(program, sacco),
                    account(program, commitment(sacco, register).to_vec()),
                ),
                (
                    sacco,
                    account(
                        program,
                        if main_ledger {
                            encode(&batch.public.sacco)
                        } else {
                            encode(&batch.public)
                        },
                    ),
                ),
            ])
            .with_private_accounts([(
                Commitment::new(&register, &private),
                Nullifier::for_account_initialization(&register),
            )]);
        Self {
            programs: ProgramWithDependencies::new(guest, program, Default::default()),
            state,
            private,
            batch,
            seed: 31,
            main_ledger,
        }
    }

    fn step(&mut self, increases: [Option<u128>; 4]) {
        let b = &self.batch;
        let Outcome {
            private,
            public,
            reports,
        } = b.evaluate().expect("reviewed outcome");
        let program = b.program;
        let sacco = b.sacco();
        let register = b.register.id();
        let parties = [signer(2), signer(3)];
        let anchor = anchor_id(program, sacco);
        let slots = [0, 1, 2, 3].map(|i| slot(program, sacco, KINDS[i], b.public.numbers[i] + 1));
        assert_ne!(slots[0], slots[1]);
        let ids = [
            register, anchor, sacco, slots[0], slots[1], slots[2], slots[3], parties[0], parties[1],
        ];
        let ask = AuthorizationSecretKey([9; 32]);
        let nsk = NullifierSecretKey::from(&ask);
        let witness = PrivateWitness {
            vpk: b.register.viewing.clone(),
            identifier: b.register.identifier,
            random_seed: [self.seed; 32],
            kind: WitnessKind::Regular { ask: Some(ask) },
            nullifier: NullifierWitness::Update {
                account: self.private.clone(),
                nsk,
                view_tag: EncryptedAccountData::compute_view_tag(
                    &b.register.nullifier,
                    &b.register.viewing,
                ),
                membership_proof: self
                    .state
                    .get_proof_for_commitment(&Commitment::new(&register, &self.private))
                    .expect("current register"),
            },
        };
        assert_eq!(witness.account_id(), register);
        let input = ProvingInput {
            shard_selectors: ids
                .map(|id| ProgramShardSelector::new(id, program))
                .to_vec(),
            signers: parties.into_iter().collect(),
            private_witnesses: vec![witness],
            instruction_data: if self.main_ledger {
                encode(&sacco_ledger_core::Instruction::PublishGroupedTotals {
                    private_v1: encode(b),
                })
            } else {
                encode(b)
            },
            ciphertext_padding: Some(512),
            ..Default::default()
        };
        let (out, proof) = execute_and_prove(input, &self.programs).expect("private execution");
        let mut expected_sacco = b.public.sacco.clone();
        let mut numbers = b.public.numbers;
        let mut expected_slots = [None, None, None, None];
        for i in 0..4 {
            assert_eq!(reports[i].as_ref().map(|r| r.increase), increases[i]);
            if let Some(amount) = increases[i] {
                let total = if i >= 2 {
                    if i == 2 {
                        &mut expected_sacco.total_loans_disbursed
                    } else {
                        &mut expected_sacco.total_loans_repaid
                    }
                } else if i == 0 {
                    &mut expected_sacco.total_deposits_savings
                } else {
                    &mut expected_sacco.total_deposits_share_capital
                };
                *total += amount;
                let n = numbers[i];
                let previous = (n > 0).then(|| slot(program, sacco, KINDS[i], n));
                numbers[i] += 1;
                let binding = b.private.frozen.expect("frozen review");
                // Exact public record layout: no register ID, receipt counts or overall total.
                expected_slots[i] = Some(encode(&(
                    sacco,
                    KINDS[i],
                    numbers[i],
                    previous,
                    &b.public.month,
                    1u32,
                    amount,
                    *total,
                    binding,
                )));
            }
        }
        assert_eq!(public.numbers, numbers);
        assert_eq!(public.sacco, expected_sacco);
        let mut permitted = [
            (
                anchor,
                Some(encode(&(1u8, commitment(sacco, register).to_vec()))),
            ),
            (
                sacco,
                Some(encode(&(
                    2u8,
                    encode(&(digest(&encode(&b.public)), b.settle, increases)),
                ))),
            ),
            (
                slots[0],
                expected_slots[0].as_ref().map(|r| encode(&(3u8, r))),
            ),
            (
                slots[1],
                expected_slots[1].as_ref().map(|r| encode(&(3u8, r))),
            ),
            (
                slots[2],
                expected_slots[2].as_ref().map(|r| encode(&(3u8, r))),
            ),
            (
                slots[3],
                expected_slots[3].as_ref().map(|r| encode(&(3u8, r))),
            ),
            (parties[0], None),
            (parties[1], None),
        ];
        if self.main_ledger {
            use sacco_ledger_core::effect::Effect;
            permitted[0].1 = Some(encode(&Effect::DepositAnchor {
                binding: commitment(sacco, register),
                enroll: false,
            }));
            permitted[1].1 = Some(encode(&Effect::GroupedTotals {
                opening: digest(&encode(&b.public.sacco)),
                increases,
            }));
            for (i, data) in expected_slots.iter().enumerate() {
                permitted[i + 2].1 = data
                    .as_ref()
                    .map(|r| encode(&Effect::GroupedReport(r.clone())));
            }
        }
        assert!(super::mixed::public_matches(
            &out, &permitted, program, parties
        ));
        let action = &out.private_actions[0];
        let note = &action.encrypted_post_state;
        let secret =
            SharedSecretKey::decapsulate(&note.epk, &[9; 32], &[1; 32]).expect("fixture key");
        let updated = EncryptionScheme::decrypt(&note.ciphertext, &secret, &action.nullifier)
            .expect("open result")
            .1;
        let expected_private = if self.main_ledger {
            let (change, _) = b.clone().ledger_review().expect("main ledger check");
            change.apply(self.private.data.shard(program))
        } else {
            encode(&private)
        };
        assert_eq!(updated.data.shard(program).as_ref(), expected_private);
        let post = Commitment::new(&register, &updated);
        assert_eq!(action.commitment, post);
        let nonces = parties.map(|id| self.state.get_account_by_id(id).nonce);
        let message = Message::from_circuit_output(nonces.to_vec(), out);
        let signatures = WitnessSet::for_message(&message, proof, &[&key(2), &key(3)]);
        let tx = PrivacyPreservingTransaction::new(message, signatures);
        if let Some(last) = increases.iter().rposition(Option::is_some) {
            rejected(
                self.state
                    .clone()
                    .with_public_accounts([(slots[last], account(program, vec![1]))]),
                &tx,
            );
            let mut changed = b.public.clone();
            if last >= 2 {
                changed.sacco.total_loans_repaid += 1;
            } else {
                changed.sacco.total_deposits_share_capital += 1;
            }
            rejected(
                self.state.clone().with_public_accounts([(
                    sacco,
                    account(
                        program,
                        if self.main_ledger {
                            encode(&changed.sacco)
                        } else {
                            encode(&changed)
                        },
                    ),
                )]),
                &tx,
            );
            let mut wrong_signer = tx.clone();
            wrong_signer.witness_set = WitnessSet::for_message(
                &tx.message,
                tx.witness_set.proof().clone(),
                &[&key(2), &key(4)],
            );
            rejected(self.state.clone(), &wrong_signer);
        }
        self.state
            .transition_from_privacy_preserving_transaction(&tx, 1, 0)
            .expect("atomic settlement");
        rejected(self.state.clone(), &tx);
        assert!(self.state.get_proof_for_commitment(&post).is_some());
        let read = |id| {
            self.state
                .get_account_by_id(id)
                .data
                .shard(program)
                .as_ref()
                .to_vec()
        };
        assert_eq!(read(anchor), commitment(sacco, register));
        assert_eq!(
            read(sacco),
            if self.main_ledger {
                encode(&public.sacco)
            } else {
                encode(&public)
            }
        );
        for (id, expected) in slots.into_iter().zip(expected_slots) {
            assert_eq!(read(id), expected.unwrap_or_default());
        }
        self.private = updated;
        self.batch.private = private;
        self.batch.public = public;
        self.batch.settle = !self.batch.settle;
        self.seed += 1;
        if !self.batch.settle {
            self.batch.evidence.salt = [self.seed; 32];
        }
    }
}

#[test]
#[ignore = "isolated capital probe and development prover required"]
fn grouped_share_settlement() {
    let mut p = Pilot::new();
    for (m, amount) in [
        (80, 100_000),
        (81, 120_000),
        (82, 80_000),
        (83, 110_000),
        (84, 90_000),
    ] {
        pay(&mut p.batch, Savings, amount, m);
        if m < 82 {
            pay(&mut p.batch, ShareCapital, amount, m)
        }
    }
    p.step([None, None, None, None]);
    pay(&mut p.batch, ShareCapital, 80_000, 82); // after cutoff
    p.step([Some(500_000), None, None, None]);
    assert_eq!(p.batch.private.through, [5, 0, 0, 0]);
    pay(&mut p.batch, ShareCapital, 110_000, 83);
    pay(&mut p.batch, Savings, 100_000, 80);
    pay(&mut p.batch, ShareCapital, 90_000, 84);
    pay(&mut p.batch, Savings, 120_000, 81);
    p.step([None, None, None, None]);
    p.step([None, Some(500_000), None, None]);
    assert_eq!(p.batch.private.through, [5, 5, 0, 0]);
    for (m, a) in [(82, 80_000), (83, 110_000), (84, 90_000)] {
        pay(&mut p.batch, Savings, a, m);
    }
    five(&mut p.batch, ShareCapital);
    p.batch.evidence.safe_to_disclose = false;
    p.step([None, None, None, None]);
    p.step([None, None, None, None]);
    assert_eq!(p.batch.private.through, [5, 5, 0, 0]);
    assert_eq!(p.batch.public.numbers, [1, 1, 0, 0]);
    p.batch.evidence.safe_to_disclose = true;
    p.step([None, None, None, None]);
    p.step([Some(500_000), Some(500_000), None, None]);
    assert_eq!(p.batch.private.through, [10, 10, 0, 0]);
    assert_eq!(p.batch.public.numbers, [2, 2, 0, 0]);
    let s = &p.batch.public.sacco;
    assert_eq!(
        (
            s.total_deposits_savings,
            s.total_deposits_share_capital,
            s.total_expenses
        ),
        (1_000_000, 1_000_000, 77)
    );
    assert_eq!(p.batch.public.month, "2027-05");
}

#[path = "capital/loans.rs"]
mod loans;

#[test]
#[ignore = "requires compiled SACCO ledger and development prover"]
fn main_ledger_grouped_settlement() {
    let mut p = Pilot::setup(true);
    #[cfg(target_os = "linux")]
    check_wallet_report(&p.batch);
    p.step([None; 4]);
    #[cfg(target_os = "linux")]
    check_wallet_report(&p.batch);
    p.step([Some(500_000), Some(500_000), Some(500_000), Some(100_000)]);
    assert_eq!(p.batch.private.through, [5; 4]);
    assert_eq!(p.batch.public.numbers, [1; 4]);
    assert_eq!(p.batch.public.sacco.total_expenses, 77);
    p.step([None; 4]);
    p.step([None; 4]);
    assert_eq!(p.batch.public.numbers, [1; 4]);
    assert_eq!(p.batch.public.month, "2027-03");
}

#[cfg(target_os = "linux")]
fn check_wallet_report(batch: &Batch) {
    use sacco_ledger_local_client::private_bridge::{approval_message, Report as WalletReport};
    use sacco_ledger_local_client::savings_signatures::SavingsSignatures as Approvals;
    let guest = Program::new(
        std::fs::read(std::env::var_os("SACCO_GUEST_ELF").expect("path"))
            .expect("ELF")
            .into(),
    )
    .expect("program");
    let sign = |n, role| {
        (
            PublicKey::new_from_private_key(&key(n)),
            Signature::new(&key(n), &approval_message(batch, role)),
        )
    };
    let mut approvals = Approvals {
        preparer: sign(2, false),
        reviewer: sign(3, true),
    };
    let build = |r, a: &Approvals| WalletReport::new(r, batch.program, guest.clone(), a);
    assert_eq!(
        build(batch.clone(), &approvals)
            .expect("authorized")
            .reference()
            .len(),
        64
    );
    let mut swapped = batch.clone();
    swapped.settle = !swapped.settle;
    assert!(build(swapped, &approvals).is_err());
    approvals.reviewer = sign(2, true);
    assert!(build(batch.clone(), &approvals).is_err());
}
