//! Trusted host fixture. The supervisor uses only its own identity key.
//! Synthetic wallet keys and the decrypted reference state stay in this test.
use super::{aid, deposit, Account, PROGRAM};
use lee::{PrivateKey, PublicKey, Signature};
use nssa_core::{Commitment, PrivateAction};
use sacco_ledger_core::{AccountId, LoanStatus, Sacco};
use sacco_ledger_local_client::auditor::{Error, Head, Kind, Record, Selection};

struct Fixture<'a> {
    live: Sacco,
    supervisor: PublicKey,
    head: Head,
    account: AccountId,
    kind: Kind,
    state: &'a Account,
}

fn identity() -> PrivateKey {
    PrivateKey::try_new([41; 32]).expect("supervisor fixture")
}

impl<'a> Fixture<'a> {
    fn new(notes: &[PrivateAction], state: &'a Account, tag: u8, kind: Kind) -> Self {
        let account = deposit::descriptor(tag).id();
        let current = Commitment::new(&account, state);
        let note = notes
            .iter()
            .find(|a| a.commitment == current)
            .expect("wallet-verified current output");
        let supervisor = PublicKey::new_from_private_key(&identity());
        let mut live = Sacco::register("Test".into(), "001".into(), aid(8), aid(2));
        live.is_verified = true;
        live.supervisory_committee
            .push(AccountId::from(&supervisor));
        Self {
            live,
            supervisor,
            account,
            kind,
            head: Head::from_verified(note),
            state,
        }
    }

    fn selection(&self) -> Selection {
        Selection {
            program: PROGRAM,
            sacco: aid(1),
            member: deposit::descriptor(6).id(),
            account: self.account,
            kind: self.kind,
            supervisor: AccountId::from(&self.supervisor),
            current: self.head.clone(),
        }
    }

    fn read(
        &self,
        selection: Selection,
        notes: &[PrivateAction],
        nonce: u8,
    ) -> Result<Record, Error> {
        let challenge = selection.challenge([nonce; 32])?;
        let sig = Signature::new(&identity(), &challenge.message());
        challenge.read(
            &self.live,
            &self.head,
            &self.supervisor,
            &sig,
            notes,
            self.state,
        )
    }
}

fn session_checks(f: &Fixture<'_>, notes: &[PrivateAction]) {
    use sacco_ledger_local_client::auditor::session::{Grant, Session, Snapshot};
    use std::time::Duration;
    let grant = || Grant {
        selection: f.selection(),
        session: [1; 32],
        finalized: 9,
        action_block: 7,
    };
    let mut view = Snapshot {
        synced: 9,
        tip: 9,
        live: f.live.clone(),
        notes: notes.to_vec(),
        account: f.state,
    };
    let mut session = Session::default();
    let ttl = Duration::from_secs(60);
    let sign = |message: [u8; 32]| Signature::new(&identity(), &message);
    let first = session.begin(grant(), &view, ttl).expect("approved");
    let sig = sign(first);
    assert!(matches!(
        session.finish(&grant(), &view, &f.supervisor, &sig),
        Ok(Record::Deposit {
            amount: 100_000,
            ..
        })
    ));
    assert!(session
        .finish(&grant(), &view, &f.supervisor, &sig)
        .is_err());
    let second = session.begin(grant(), &view, ttl).expect("new request");
    assert_ne!(first, second);
    assert!(session
        .finish(&grant(), &view, &f.supervisor, &sig)
        .is_err());
    assert!(session
        .finish(&grant(), &view, &f.supervisor, &sign(second))
        .is_err());
    for case in 0..8 {
        let mut changed = grant();
        let mut other = Snapshot {
            synced: 9,
            tip: 9,
            live: f.live.clone(),
            notes: notes.to_vec(),
            account: f.state,
        };
        let signature = sign(session.begin(grant(), &view, ttl).expect("issue"));
        match case {
            0 => other.live.supervisory_committee.clear(),
            1 => changed.session = [2; 32],
            2 => changed.selection.member = aid(90),
            3 => other.tip += 1,
            4 => other.synced -= 1,
            5 => other.notes.clear(),
            6 => other.notes.extend_from_slice(notes),
            _ => session.cancel(),
        }
        assert!(session
            .finish(&changed, &other, &f.supervisor, &signature)
            .is_err());
    }
    assert!(session.begin(grant(), &view, Duration::ZERO).is_err());
    view.live.supervisory_committee.clear();
    assert!(session.begin(grant(), &view, ttl).is_err());
}

pub(super) fn deposit_checks(notes: &[PrivateAction], member: &Account, receipt: &Account) {
    let mut f = Fixture::new(notes, member, 6, Kind::Member);
    assert!(matches!(
        f.read(f.selection(), notes, 1),
        Ok(Record::Balances {
            savings: 100_000,
            shares: 0
        })
    ));
    let deposit = Fixture::new(notes, receipt, 7, Kind::Deposit);
    session_checks(&deposit, notes);
    assert!(matches!(
        deposit.read(deposit.selection(), notes, 2),
        Ok(Record::Deposit {
            amount: 100_000,
            confirmed: false,
            ..
        })
    ));
    assert!(matches!(f.read(f.selection(), &[], 3), Err(Error::Missing)));
    let mut wrong = f.selection();
    wrong.member = aid(77);
    assert!(matches!(f.read(wrong, notes, 4), Err(Error::Denied)));
    let mut wrong = f.selection();
    wrong.sacco = aid(78);
    assert!(matches!(f.read(wrong, notes, 5), Err(Error::Denied)));
    let mut wrong = f.selection();
    wrong.account = deposit.account;
    assert!(matches!(f.read(wrong, notes, 6), Err(Error::Inconsistent)));
    let first = f.selection().challenge([7; 32]).expect("request");
    let sig = Signature::new(&identity(), &first.message());
    let replay = f.selection().challenge([8; 32]).expect("fresh request");
    assert!(matches!(
        replay.read(&f.live, &f.head, &f.supervisor, &sig, notes, f.state),
        Err(Error::Denied)
    ));
    let other = PublicKey::new_from_private_key(&PrivateKey::try_new([42; 32]).expect("other"));
    assert!(matches!(
        first.read(&f.live, &f.head, &other, &sig, notes, f.state),
        Err(Error::Denied)
    ));
    let check = f.selection().challenge([55; 32]).expect("fresh request");
    let signed = Signature::new(&identity(), &check.message());
    assert!(matches!(
        check.read(&f.live, &f.head, &f.supervisor, &signed, notes, receipt),
        Err(Error::Inconsistent)
    ));
    let supervisor = AccountId::from(&f.supervisor);
    assert!(!sacco_ledger_core::is_approver(&f.live, &supervisor));
    f.live.approvers.push(supervisor);
    assert!(matches!(
        f.read(f.selection(), notes, 9),
        Err(Error::Denied)
    ));
    f.live.approvers.clear();
    f.live.supervisory_committee.clear();
    assert!(matches!(
        f.read(f.selection(), notes, 10),
        Err(Error::Denied)
    ));
}

pub(super) fn payout(notes: &[PrivateAction], receipt: &Account) {
    let f = Fixture::new(notes, receipt, 11, Kind::Disbursement);
    let entry: sacco_ledger_core::transition::register::DisbursementEntry =
        sacco_ledger_core::codec::decode(receipt.data.shard(PROGRAM)).expect("payout format");
    assert!(entry.sacco == aid(1), "payout SACCO");
    assert!(entry.member == f.selection().member, "payout member");
    assert!(entry.receipt == f.account, "payout account");
    let view = f
        .read(f.selection(), notes, 11)
        .expect("authorized payout read");
    let Record::Disbursement { principal } = view else {
        panic!("payout type")
    };
    assert_eq!(principal, entry.transfer.principal);
}

pub(super) fn loan_checks(
    prior: &[PrivateAction],
    updates: &[PrivateAction],
    loan: &Account,
    receipt: &Account,
    tag: u8,
    amount: u128,
    prior_loan: &Account,
) {
    let previous = Fixture::new(prior, prior_loan, 10, Kind::Loan);
    let before =
        sacco_ledger_core::codec::decode::<sacco_ledger_core::Loan>(prior_loan.data.shard(PROGRAM))
            .expect("previous loan")
            .repaid_amount;
    let f = Fixture::new(updates, loan, 10, Kind::Loan);
    let payment = Fixture::new(updates, receipt, tag, Kind::Repayment);
    assert!(
        matches!(payment.read(payment.selection(),updates,tag),Ok(Record::Repayment{amount:value}) if value==amount)
    );
    // Older notes appear last. A reader that picks the last match would be wrong.
    let history = [updates, prior].concat();
    let view = f
        .read(f.selection(), &history, tag + 10)
        .expect("approved loan");
    let Record::Loan {
        principal,
        repaid,
        status,
    } = view
    else {
        panic!("expected loan")
    };
    assert_eq!((principal, repaid), (200_000, before + amount));
    if repaid == principal {
        assert_eq!(status, LoanStatus::Repaid);
    }
    assert!(matches!(
        f.read(f.selection(), prior, tag + 20),
        Err(Error::Missing)
    ));
    // A valid signature for the previous version of this same loan must
    // fail even when both versions are available to the trusted wallet.
    let stale = previous.selection();
    assert!(matches!(
        f.read(stale, &history, tag + 30),
        Err(Error::Denied)
    ));
    let mut duplicated = history;
    duplicated.extend_from_slice(updates);
    assert!(matches!(
        f.read(f.selection(), &duplicated, tag + 40),
        Err(Error::Inconsistent)
    ));
}
