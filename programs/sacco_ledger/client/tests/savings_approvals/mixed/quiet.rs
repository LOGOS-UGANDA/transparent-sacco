//! Continue from December's settled LEZ output. All keys and receipts are synthetic.
use super::*;
use sacco_ledger_core::transition::register::savings::{checkpoint::review, Review};

struct Month {
    host: Host,
    rows: Vec<Entry>,
    state: V03State,
    private: Account,
}

impl Month {
    // Keep the last good copy until the new transaction and its private output agree.
    fn stage(&self, month: &'static str) -> Self {
        let h = &self.host;
        Self {
            host: Host {
                scope: h.scope,
                public: h.public.clone(),
                book: h.book.clone(),
                head: h.head,
                record: h.record.clone(),
                report: h.report,
                month,
                journal: h.journal.clone(),
                evidence: h.evidence.clone(),
                approvals: None,
                conflict: false,
                before_write: None,
            },
            rows: self.rows.clone(),
            state: self.state.clone(),
            private: self.private.clone(),
        }
    }

    fn advance(
        &self,
        programs: &ProgramWithDependencies,
        keys: &PrivateAccount,
        period: (&'static str, &str),
        amounts: &[u128],
        reason: Option<HoldReason>,
        seed: u8,
    ) -> (Self, PrivacyPreservingTransaction) {
        let (month, next) = period;
        let mut staged = self.stage(month);
        let h = &mut staged.host;
        let rows = &mut staged.rows;
        let Scope {
            program,
            sacco,
            register,
        } = h.scope;
        let parties = [signer(2), signer(3)];
        let anchor = anchor_id(program, sacco);
        let binding = commitment(sacco, register);
        let number = h.report + 1;
        let slot = report_id(program, sacco, number);
        let prior_version = h.settled_version();
        let prior = (&self.host.book, &self.host.record, self.rows.len() as u64);
        let network = h.evidence.as_ref().expect("fixture").network;
        let opening = digest(&encode(&(&h.public, h.report, month, network)));
        for amount in amounts {
            add(h, rows, DepositType::Savings, signer(2), *amount);
        }
        let version = freeze(h, signer(2), rows, &[]).expect("monthly freeze");
        let (proposal, head, public_effect, record) = if let Some(reason) = reason {
            let decision = review(h, signer(2), version, rows, &[]).expect("review");
            assert_eq!(
                decision,
                if reason == HoldReason::NoActivity {
                    Review::NoNewSavings
                } else {
                    Review::Hold
                }
            );
            assert!(
                preview(h, people(), version, rows, &[]).is_err(),
                "cannot approve unsafe savings"
            );
            carry(h, signer(2), version, reason, rows, &[]).expect("keep pending");
            assert!(
                freeze(h, signer(2), rows, &[]).is_err(),
                "cannot reopen month"
            );
            (None, h.head, encode(&(4u8, encode(&opening))), None)
        } else {
            h.evidence.as_mut().expect("fixture").salt = [seed; 32];
            let report = preview(h, people(), version, rows, &[]).expect("five members");
            assert_eq!(
                (report.opening, report.increase, report.closing),
                (1_070_000, 500_000, 1_570_000)
            );
            h.approvals = Some(signatures(&report));
            approve(h, &report, rows, &[]).expect("two approvals");
            confirm_approval(h, &report, rows, &[]).expect("exact signed review");
            let record = approved_successor(h, &report, rows, &[]).expect("successor");
            let effect = encode(&(2u8, encode(&(opening, 500_000u128, 1_570_000u128))));
            (Some(report), record.head(), effect, Some(record))
        };
        let slot_effect = proposal.as_ref().map(|r| {
            encode(&(
                3u8,
                encode(&Release {
                    sacco,
                    number,
                    previous: Some(report_id(program, sacco, h.report)),
                    month: month.into(),
                    policy: 1,
                    increase: 500_000,
                    closing: 1_570_000,
                    approval: r.binding(),
                }),
            ))
        });
        let ask = AuthorizationSecretKey([9; 32]);
        let nsk = NullifierSecretKey::from(&ask);
        let leaf = Commitment::new(&register, &self.private);
        let witness = PrivateWitness {
            vpk: keys.viewing.clone(),
            identifier: keys.identifier,
            random_seed: [seed; 32],
            kind: WitnessKind::Regular { ask: Some(ask) },
            nullifier: NullifierWitness::Update {
                account: self.private.clone(),
                nsk,
                view_tag: EncryptedAccountData::compute_view_tag(&keys.nullifier, &keys.viewing),
                membership_proof: self
                    .state
                    .get_proof_for_commitment(&leaf)
                    .expect("last output"),
            },
        };
        assert_eq!(witness.account_id(), register);
        let input = ProvingInput {
            shard_selectors: [register, anchor, sacco, slot, parties[0], parties[1]]
                .map(|a| ProgramShardSelector::new(a, program))
                .to_vec(),
            signers: parties.into_iter().collect(),
            private_witnesses: vec![witness],
            ciphertext_padding: Some(512),
            instruction_data: encode(&(
                keys,
                &h.book,
                &h.record,
                &h.public,
                (h.report, month, network, &proposal),
                &*rows,
                Vec::<RepaymentEntry>::new(),
                prior_version,
                Some(prior),
            )),
            ..Default::default()
        };
        let (out, proof) = execute_and_prove(input, programs).expect("monthly execution");
        let permitted = [
            (anchor, Some(encode(&(1u8, binding.to_vec())))),
            (sacco, Some(public_effect)),
            (slot, slot_effect),
            (parties[0], None),
            (parties[1], None),
        ];
        assert!(public_matches(&out, &permitted, program, parties));
        let position = |action: &nssa_core::PrivateAction| {
            if let Some(report) = &proposal {
                private_result(action, h, report, head)
            } else {
                private_position(action, h, head, h.report, prior_version)
            }
        };
        let proposed = position(&out.private_actions[0]).expect("check before signing");
        let nonces = parties.map(|a| self.state.get_account_by_id(a).nonce);
        let message = Message::from_circuit_output(nonces.to_vec(), out);
        let signatures = WitnessSet::for_message(&message, proof, &[&key(2), &key(3)]);
        let tx = PrivacyPreservingTransaction::new(message, signatures);
        staged
            .state
            .transition_from_privacy_preserving_transaction(&tx, 3, 0)
            .expect("settlement");
        reject(staged.state.clone(), &tx);
        // Simulate loss of the reply. Restore the signed request and reconcile it
        // with the current month before adopting the private checkpoint.
        let restored: PrivacyPreservingTransaction = decode(&encode(&tx)).expect("restore request");
        let action = &restored.message.private_actions[0];
        let actual = position(action).expect("restore output");
        assert!(actual == proposed);
        assert!(staged
            .state
            .get_proof_for_commitment(&action.commitment)
            .is_some());
        if let (Some(report), Some(record)) = (&proposal, record) {
            resume(
                &staged.state,
                h,
                report,
                rows,
                &restored,
                record.bytes(),
                next,
            )
            .expect("resume release");
        } else {
            assert!(staged
                .state
                .get_account_by_id(slot)
                .data
                .shard(program)
                .is_empty());
            assert_eq!((h.report, h.public.total_deposits_savings), (2, 1_070_000));
            assert!(private_position(action, h, self.host.head, h.report, prior_version).is_err());
            let status = recover(h, signer(2), rows, &[]).expect("recover pending receipts");
            assert!(status.last_hold == reason.map(|r| (version, r)));
        }
        assert_eq!(
            staged
                .state
                .get_account_by_id(sacco)
                .data
                .shard(program)
                .as_ref(),
            encode(&(&h.public, h.report, next, network))
        );
        staged.private = actual;
        (staged, tx)
    }
}

pub(super) fn exercise(
    host: Host,
    rows: Vec<Entry>,
    state: V03State,
    private: Account,
    programs: &ProgramWithDependencies,
    keys: &PrivateAccount,
) {
    let december = Month {
        host,
        rows,
        state,
        private,
    };
    let jan = ("2027-01", "2027-02");
    let (_, empty) = december.advance(programs, keys, jan, &[], Some(HoldReason::NoActivity), 21);
    let (january, held) = december.advance(
        programs,
        keys,
        jan,
        &[100_000, 120_000],
        Some(HoldReason::Privacy),
        22,
    );
    assert_eq!(
        encode(&empty.message.public_actions),
        encode(&held.message.public_actions)
    );
    assert_eq!(encode(&empty.message).len(), encode(&held.message).len());
    reject(january.state.clone(), &empty);
    let (february, _) = january.advance(
        programs,
        keys,
        ("2027-02", "2027-03"),
        &[],
        Some(HoldReason::Privacy),
        23,
    );
    assert!(february.host.book == january.host.book);
    assert!(february.host.head != january.host.head);
    let (march, _) = february.advance(
        programs,
        keys,
        ("2027-03", "2027-04"),
        &[80_000, 110_000, 90_000],
        None,
        24,
    );
    assert_eq!(
        (march.host.report, march.host.public.total_deposits_savings),
        (3, 1_570_000)
    );
    let status = recover(&march.host, signer(2), &march.rows, &[]).expect("March recovered");
    assert!(status.last_hold.is_none() && status.active_version.is_none());
    assert_eq!(march.rows.len(), december.rows.len() + 5);
}
