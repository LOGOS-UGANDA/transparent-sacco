use super::*;
use crate::codec::encode;
use crate::transition::register::{link, Decision, Request};
use crate::Deposit;

fn id(n: u8) -> AccountId {
    AccountId::new([n; 32])
}

fn start() -> Opening {
    Opening {
        sacco: id(200),
        through: 0,
        reported: 0,
    }
}

fn savings(amounts: &[u128]) -> Vec<Entry> {
    amounts
        .iter()
        .enumerate()
        .map(|(i, &amount)| {
            let n = u8::try_from(i + 1).expect("small fixture");
            Entry {
                category_number: u64::from(n),
                request: Request {
                    id: [n; 32],
                    provider: "MTN".into(),
                    destination: "merchant".into(),
                    receipt: id(n),
                    payment: Deposit {
                        sacco_id: start().sacco,
                        member_id: id(n + 1),
                        amount,
                        deposit_type: DepositType::Savings,
                        reference: format!("REF-{n}"),
                        recorded_by: id(201),
                        confirmed_by_member: false,
                    },
                },
            }
        })
        .collect()
}

// Commit even malformed fixtures to exercise checks beyond the fingerprint.
fn snapshot(rows: &[Entry]) -> Register {
    let mut book = Register::new(start().sacco);
    for row in rows {
        book.counts[row.request.payment.deposit_type as usize] += 1;
        book.tip = link(book.tip, &row.acceptance());
    }
    book
}

fn review(rows: &[Entry]) -> Result<Review, Error> {
    calculate(&snapshot(rows), start(), rows, &[])
}

#[test]
fn mixed_history_counts_original_savings_once_and_keeps_later_receipts_out() {
    let mut rows = savings(&[200_000; 46]);
    rows[40].request.payment.amount = 500_000;
    rows[41].request.payment.amount = 300_000;
    rows[42].request.payment.amount = 700_000;
    rows[44].request.payment.amount = 300_000;
    let mut share = rows.pop().expect("last");
    share.request.payment.deposit_type = DepositType::ShareCapital;
    share.category_number = 1;
    rows.insert(42, share);

    let mut book = Register::new(start().sacco);
    for (i, row) in rows.iter().enumerate() {
        let Decision::Append { register, .. } = book
            .check(&rows[..i], row.request.clone(), row.category_number)
            .expect("accept")
        else {
            panic!("unexpected replay")
        };
        book = register;
    }
    let opening = Opening {
        through: 40,
        reported: 8_000_000,
        ..start()
    };
    let expected = Ok(Review::Candidate {
        increase: 2_000_000,
        closing: 10_000_000,
    });
    let before = encode(&book);
    assert_eq!(calculate(&book, opening, &rows, &[]), expected);
    rows[43].request.payment.confirmed_by_member = true;
    assert_eq!(calculate(&book, opening, &rows, &[]), expected);
    assert_eq!(encode(&book), before);
    assert_eq!(
        calculate(
            &book,
            Opening {
                through: 45,
                reported: 10_000_000,
                ..start()
            },
            &rows,
            &[]
        ),
        Ok(Review::NoNewSavings)
    );
    rows.remove(42);
    assert_eq!(
        calculate(&book, opening, &rows, &[]),
        Err(Error::InvalidHistory)
    );
}

#[test]
fn freeze_rejects_extra_missing_reordered_duplicate_and_changed_rows() {
    let mut rows = savings(&[10; 7]);
    let frozen = snapshot(&rows[..6]);
    let invalid = |r: &[Entry]| {
        assert_eq!(
            calculate(&frozen, start(), r, &[]),
            Err(Error::InvalidHistory)
        )
    };
    invalid(&rows);
    invalid(&rows[..5]);
    rows.pop();
    rows.swap(1, 3);
    invalid(&rows);
    rows.swap(1, 3);
    rows[2].request.payment.amount += 1;
    invalid(&rows);
    rows[2] = rows[1].clone();
    invalid(&rows);
}

#[test]
fn opening_must_match_the_sacco_and_entire_reported_prefix() {
    let rows = savings(&[10; 6]);
    for opening in [
        Opening {
            sacco: id(99),
            ..start()
        },
        Opening {
            through: 7,
            ..start()
        },
        Opening {
            through: 1,
            reported: 9,
            ..start()
        },
        Opening {
            reported: 10,
            ..start()
        },
    ] {
        assert_eq!(
            calculate(&snapshot(&rows), opening, &rows, &[]),
            Err(Error::InvalidOpening)
        );
    }
}

#[test]
fn quiet_or_held_groups_never_consume_pending_savings() {
    assert_eq!(review(&[]), Ok(Review::NoNewSavings));
    let mut rows = savings(&[10; 5]);
    let mut shares = rows[..1].to_vec();
    shares[0].request.payment.deposit_type = DepositType::ShareCapital;
    assert_eq!(review(&shares), Ok(Review::NoNewSavings));
    assert_eq!(review(&rows[..4]), Ok(Review::Hold));
    assert_eq!(
        review(&rows),
        Ok(Review::Candidate {
            increase: 50,
            closing: 50
        })
    );
    for row in &mut rows {
        row.request.payment.member_id = id(1);
    }
    assert_eq!(review(&rows), Ok(Review::Hold));
}

#[test]
fn combine_members_before_testing_exact_cap_and_fractional_remainder() {
    let mut rows = savings(&[20, 15, 15, 15, 15, 20]);
    rows[5].request.payment.member_id = rows[0].request.payment.member_id;
    assert_eq!(
        review(&rows),
        Ok(Review::Candidate {
            increase: 100,
            closing: 100
        })
    );
    rows[5].request.payment.amount += 1;
    assert_eq!(review(&rows), Ok(Review::Hold)); // 41 of 101, never round up
    rows[1].request.payment.amount -= 1;
    assert_eq!(review(&rows), Ok(Review::Hold)); // 41 of 100
}

#[test]
fn authenticated_but_inconsistent_deposits_are_rejected() {
    let rows = savings(&[10; 5]);
    let mut bad = rows.clone();
    bad[1].request.payment.reference = rows[0].request.payment.reference.clone();
    assert_eq!(review(&bad), Err(Error::InvalidHistory));
    bad[1] = rows[1].clone();
    bad[1].request.id = rows[0].request.id;
    assert_eq!(review(&bad), Err(Error::InvalidHistory));
    bad[1] = rows[1].clone();
    bad[1].request.receipt = rows[0].request.receipt;
    assert_eq!(review(&bad), Err(Error::InvalidHistory));
    bad[1] = rows[1].clone();
    bad[1].category_number = 3;
    assert_eq!(review(&bad), Err(Error::InvalidHistory));
    bad[1].request.payment.deposit_type = DepositType::ShareCapital;
    assert_eq!(review(&bad), Err(Error::InvalidHistory));
    bad[1] = rows[1].clone();
    bad[1].request.payment.sacco_id = id(55);
    assert_eq!(review(&bad), Err(Error::InvalidHistory));
}

#[test]
fn require_complete_repayments_and_reject_reused_incoming_transfers() {
    let rows = savings(&[10; 5]);
    let mut book = snapshot(&rows);
    let mut payment = RepaymentEntry {
        sacco: start().sacco,
        member: id(42),
        loan: id(65),
        receipt: id(120),
        recorder: id(201),
        category_number: 1,
        request_id: [110; 32],
        provider: "MTN".into(),
        destination: "merchant".into(),
        reference: "LOAN".into(),
        amount: 100,
    };
    book.repayments.count = 1;
    book.repayments.tip = payment.link([0; 32]);
    assert_eq!(
        calculate(&book, start(), &rows, &[]),
        Err(Error::InvalidHistory)
    );
    assert_eq!(
        calculate(&book, start(), &rows, &[payment.clone()]),
        Ok(Review::Candidate {
            increase: 50,
            closing: 50
        })
    );
    payment.reference = rows[0].request.payment.reference.clone();
    book.repayments.tip = payment.link([0; 32]);
    assert_eq!(
        calculate(&book, start(), &rows, &[payment]),
        Err(Error::InvalidHistory)
    );
}

#[test]
fn amount_limits_do_not_wrap_or_reject_a_valid_maximum() {
    let rows = savings(&[u128::MAX / 5; 5]);
    assert_eq!(
        review(&rows),
        Ok(Review::Candidate {
            increase: u128::MAX,
            closing: u128::MAX
        })
    );
    let rows = savings(&[u128::MAX, 1]);
    assert_eq!(review(&rows), Err(Error::Overflow));
    assert_eq!(
        calculate(
            &snapshot(&rows),
            Opening {
                through: 1,
                reported: u128::MAX,
                ..start()
            },
            &rows,
            &[]
        ),
        Err(Error::Overflow)
    );
}

#[test]
fn measure_full_pilot_and_reject_oversize_input_without_truncation() {
    let mut rows = savings(&[1; MAX_ENTRIES + 1]);
    for row in &mut rows {
        let spare = MAX_BYTES - encode(row).len();
        row.request.payment.reference.push_str(&"X".repeat(spare));
    }
    let full = &rows[..MAX_ENTRIES];
    let bytes = encode(&full).len();
    assert_eq!(bytes, MAX_ENTRIES * MAX_BYTES + 4);
    let book = snapshot(full);
    let now = std::time::Instant::now();
    let result = calculate(&book, start(), full, &[]);
    println!(
        "{} deposits, {bytes} Borsh bytes including length, local host {:?}",
        full.len(),
        now.elapsed()
    );
    assert_eq!(
        result,
        Ok(Review::Candidate {
            increase: MAX_ENTRIES as u128,
            closing: MAX_ENTRIES as u128
        })
    );
    assert_eq!(calculate(&book, start(), &rows, &[]), Err(Error::Capacity));
    rows[0].request.payment.reference.push('X');
    assert_eq!(review(&rows[..5]), Err(Error::InvalidHistory));
}
