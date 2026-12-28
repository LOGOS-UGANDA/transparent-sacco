use super::*;

#[test]
fn seven_million_backup_cannot_replace_ten_million_or_reset_its_cutoff() {
    let (mut host, mut rows) = setup(70);
    host.settle_fixture(7_000_000);
    let old = host.state.clone();
    let old_head = host.head;
    for _ in 0..30 {
        host.append(&mut rows, DepositType::Savings);
    }
    host.settle_fixture(10_000_000);
    let current = host.state.clone();
    let head = host.head;
    host.state = old;
    assert!(matches!(
        recover(&host, aid(2), &rows, &[]),
        Err(Error::InvalidCheckpoint)
    ));
    // Even if the host erroneously restores both private values, the public
    // savings total is independently checked against this older opening.
    host.head = old_head;
    assert!(matches!(
        recover(&host, aid(2), &rows, &[]),
        Err(Error::InvalidOpening)
    ));
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::InvalidOpening)
    );
    host.state = current;
    host.head = head;
    let v = freeze(&mut host, aid(2), &rows, &[]).expect("corrected");
    assert_eq!(
        review(&mut host, aid(2), v, &rows, &[]),
        Ok(Review::NoNewSavings)
    );
    assert_eq!(host.db.sacco(aid(1)).total_deposits_savings, 10_000_000);
}

#[test]
fn equal_totals_cannot_resurrect_an_expired_review() {
    let (mut host, rows) = setup(4);
    let v = freeze(&mut host, aid(2), &rows, &[]).expect("freeze");
    let active = host.state.clone();
    let old_head = host.head;
    carry(&mut host, aid(2), v, HoldReason::Privacy, &rows, &[]).expect("hold");
    assert_ne!(host.head, old_head);
    let held = host.state.clone();
    host.state = active;
    assert_eq!(
        review(&mut host, aid(2), v, &rows, &[]),
        Err(Error::InvalidCheckpoint)
    );
    assert!(recover(&host, aid(2), &rows, &[]).is_err());
    host.state = held;
    host.head = None;
    assert!(recover(&host, aid(2), &rows, &[]).is_err());
    assert_eq!(
        freeze(&mut host, aid(2), &rows, &[]),
        Err(Error::InvalidCheckpoint)
    );
}

#[test]
fn restore_checks_history_binding_and_authority_before_returning_a_version() {
    let (mut host, mut rows) = setup(5);
    let v = freeze(&mut host, aid(2), &rows, &[]).expect("freeze");
    host.append(&mut rows, DepositType::ShareCapital);
    assert!(recover(&host, aid(2), &rows[..5], &[]).is_err());
    assert!(carry(&mut host, aid(2), v, HoldReason::Privacy, &rows[..5], &[]).is_err());
    host.signed.clear();
    assert!(matches!(
        recover(&host, aid(2), &rows, &[]),
        Err(Error::Unauthorized)
    ));
    host.signed = vec![aid(2), host.scope.register];
    let (other, _) = setup(1);
    let foreign = Record::from_finalized(
        Scope {
            program: aid(81),
            ..other.scope
        },
        0,
        None,
        0,
        Register::new(aid(1)),
    )
    .expect("different deployment");
    host.state = Some(foreign.bytes().to_vec());
    host.head = Some(foreign.head());
    assert!(matches!(
        recover(&host, aid(2), &rows, &[]),
        Err(Error::InvalidBinding)
    ));
}

#[test]
fn corrupt_missing_and_oversized_backups_do_not_reinitialize() {
    let (mut host, rows) = setup(5);
    let good = host.state.clone().expect("record");
    assert_eq!(good.len(), 359);
    let mut changed = good.clone();
    changed[42] ^= 1;
    let mut extra = good.clone();
    extra.push(0);
    for backup in [
        None,
        Some(vec![]),
        Some(good[..358].to_vec()),
        Some(changed),
        Some(extra),
    ] {
        host.state = backup;
        assert!(recover(&host, aid(2), &rows, &[]).is_err());
        assert_eq!(
            freeze(&mut host, aid(2), &rows, &[]),
            Err(Error::InvalidCheckpoint)
        );
    }
    host.state = Some(good);
    assert_eq!(freeze(&mut host, aid(2), &rows, &[]), Ok(1));
}

#[test]
fn competing_writer_and_save_failure_leave_prior_position_usable() {
    let (mut host, rows) = setup(5);
    let head = host.head.expect("authoritative");
    host.fail_commit = true;
    assert!(freeze(&mut host, aid(2), &rows, &[]).is_err());
    assert_eq!(host.head, Some(head));
    host.fail_commit = false;
    let version = freeze(&mut host, aid(2), &rows, &[]).expect("retry");
    assert_eq!(version, 1);
    let stale = Record::from_finalized(host.scope, 0, None, 0, Register::new(aid(1))).expect("old");
    assert!(host.commit_checkpoint(head, stale).is_err());
    host.fail_commit = true;
    assert!(carry(
        &mut host,
        aid(2),
        version,
        HoldReason::Reconciliation,
        &rows,
        &[]
    )
    .is_err());
    assert_eq!(
        recover(&host, aid(2), &rows, &[])
            .expect("unchanged")
            .active_version,
        Some(1)
    );
}

// File durability exercise with synthetic data only. This test double has
// no encryption and must never be used for member records.
#[cfg(target_os = "linux")]
pub(super) struct Synthetic;

#[cfg(target_os = "linux")]
impl sacco_ledger_program::checkpoint_store::Protection for Synthetic {
    fn seal(&self, private: &[u8]) -> std::io::Result<Vec<u8>> {
        Ok([b"fixture".as_slice(), private].concat())
    }
    fn open(&self, data: &[u8]) -> std::io::Result<Vec<u8>> {
        data.strip_prefix(b"fixture")
            .map(|bytes| bytes.to_vec())
            .ok_or_else(|| std::io::ErrorKind::InvalidData.into())
    }
}

#[cfg(target_os = "linux")]
#[test]
fn reopen_files_after_interrupted_save_freeze_and_carry() {
    use sacco_ledger_program::checkpoint_store::Store;
    use std::{fs, os::unix::fs::DirBuilderExt};
    let target = std::env::current_exe()
        .expect("test binary")
        .parent()
        .expect("deps")
        .to_owned();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = target.join(format!("savings-fixture-{unique}"));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .expect("private directory");
    let authority = target.join(format!("savings-pin-{unique}"));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&authority)
        .expect("separate authority");
    assert!(Store::new(&dir, &dir, Synthetic).is_err());
    let open = || Store::new(&dir, &authority, Synthetic).expect("reopen protected storage");
    let (mut host, mut rows) = setup(4);
    let start =
        Record::from_finalized(host.scope, 0, None, 0, Register::new(aid(1))).expect("opening");
    open().provision(&start).expect("seed");
    assert!(open().provision(&start).is_err());
    host.head = None;
    host.disk = Some(open());
    host.state = None;
    host.fail_commit = true;
    assert!(freeze(&mut host, aid(2), &rows, &[]).is_err());
    host.disk = Some(open());
    assert_eq!(
        recover(&host, aid(2), &rows, &[])
            .expect("prior")
            .active_version,
        None
    );
    host.fail_commit = false;
    let v = freeze(&mut host, aid(2), &rows, &[]).expect("retry");
    assert!(open().commit(start.head(), &start).is_err());
    assert!(host.head.is_none());
    host.state = None;
    host.disk = Some(open());
    host.append(&mut rows, DepositType::Savings);
    assert_eq!(
        recover(&host, aid(2), &rows, &[])
            .expect("active")
            .active_version,
        Some(v)
    );
    assert_eq!(review(&mut host, aid(2), v, &rows, &[]), Ok(Review::Hold));
    carry(&mut host, aid(2), v, HoldReason::Privacy, &rows, &[]).expect("hold");
    host.state = None;
    host.disk = Some(open());
    let status = recover(&host, aid(2), &rows, &[]).expect("carried");
    assert_eq!(status.active_version, None);
    assert!(status.last_hold == Some((v, HoldReason::Privacy)));
    host.month = Some("2027-01");
    let second = freeze(&mut host, aid(2), &rows, &[]).expect("all five");
    host.state = None;
    host.disk = Some(open());
    assert_eq!(
        review(&mut host, aid(2), second, &rows, &[]),
        Ok(Review::Candidate {
            increase: 500_000,
            closing: 500_000
        })
    );
    assert_eq!(host.db.sacco(aid(1)).total_deposits_savings, 0);
    assert!(host.head.is_none() && host.state.is_none());
    // Loss of the independent pin cannot silently select a backup or re-enroll.
    fs::write(authority.join("savings/head"), b"truncated").expect("damage synthetic pin");
    assert!(recover(&host, aid(2), &rows, &[]).is_err());
    assert!(open().provision(&start).is_err());
}
