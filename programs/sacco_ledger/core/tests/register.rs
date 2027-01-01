use sacco_ledger_core::{
    codec::{decode, encode},
    transition::register::{Decision, Entry, Error, Register, Request},
    AccountId, Deposit, DepositType,
};

fn id(value: u8) -> AccountId {
    AccountId::new([value; 32])
}

fn payment(n: u8) -> Request {
    Request {
        id: [n; 32],
        provider: "MTN".into(),
        destination: "merchant-1".into(),
        receipt: id(n),
        payment: Deposit {
            sacco_id: id(1),
            member_id: id(6),
            amount: 100_000,
            deposit_type: DepositType::Savings,
            reference: format!("MPZA-{n}"),
            recorded_by: id(2),
            confirmed_by_member: false,
        },
    }
}

fn append(book: &Register, history: &mut Vec<Entry>, request: Request, number: u64) -> Register {
    let Decision::Append { register, entry } = book.check(history, request, number).expect("valid")
    else {
        panic!("unexpected replay")
    };
    assert_eq!(entry.category_number, number);
    history.push(*entry);
    decode(&encode(&register)).expect("persisted register")
}

#[test]
fn lost_response_and_two_devices_preserve_one_credit_decision() {
    let mut history = Vec::new();
    let book = append(&Register::new(id(1)), &mut history, payment(7), 1);
    assert!(
        matches!(book.check(&history,payment(7),1), Ok(Decision::Replay {receipt,category_number:1}) if receipt == id(7))
    );
    let mut changed = payment(7);
    changed.payment.amount += 1;
    assert!(matches!(
        book.check(&history, changed, 2),
        Err(Error::ConflictingRequest)
    ));
    let mut other = payment(8);
    other.payment.reference = " MPZA-7 ".into();
    other.provider = "mtn".into();
    other.payment.deposit_type = DepositType::ShareCapital;
    other.payment.recorded_by = id(3);
    assert!(matches!(
        book.check(&history, other, 1),
        Err(Error::DuplicateSource)
    ));
    assert!(matches!(
        book.check(&history, payment(8), 1),
        Err(Error::StaleSequence)
    ));
    let book = append(&book, &mut history, payment(8), 2);
    let mut shares = payment(9);
    shares.payment.deposit_type = DepositType::ShareCapital;
    let book = append(&book, &mut history, shares, 1);
    let mut duplicate = payment(10);
    duplicate.payment.reference = "MPZA-7".into();
    assert!(matches!(
        book.check(&history, duplicate, 3),
        Err(Error::DuplicateSource)
    ));
}

#[test]
fn missing_reordered_or_forged_history_fails_even_for_retry() {
    let mut history = Vec::new();
    let book = append(&Register::new(id(1)), &mut history, payment(7), 1);
    let book = append(&book, &mut history, payment(8), 2);
    let invalid = |h: &[Entry]| {
        assert!(matches!(
            book.check(h, payment(7), 1),
            Err(Error::InvalidHistory)
        ))
    };
    invalid(&history[1..]);
    history.reverse();
    invalid(&history);
    history.reverse();
    history[1].request.payment.amount += 1;
    invalid(&history);
}

#[test]
fn rejects_wrong_sacco_blank_source_and_overflowing_receipt() {
    let book = Register::new(id(1));
    assert!(matches!(
        Register::new(id(99)).check(&[], payment(7), 1),
        Err(Error::WrongSacco)
    ));
    let mut p = payment(7);
    p.payment.reference = "  ".into();
    assert!(matches!(
        book.check(&[], p.clone(), 1),
        Err(Error::InvalidPayment)
    ));
    p.payment.reference = "A".into();
    let spare = 359
        - encode(&Entry {
            request: p.clone(),
            category_number: 1,
        })
        .len();
    p.payment.reference.push_str(&"A".repeat(spare));
    assert!(book.check(&[], p.clone(), 1).is_ok());
    p.payment.reference.push('A');
    assert!(matches!(book.check(&[], p, 1), Err(Error::Capacity)));
}

#[test]
fn deposit_only_layout_keeps_prior_history_when_upgraded() {
    use sacco_ledger_core::transition::register::accept;
    let mut history = vec![];
    let first = append(&Register::new(id(1)), &mut history, payment(7), 1);
    let old = encode(&first);
    let original_layout = &old[..80];
    let mut next = payment(8);
    next.payment.reference = "NEW-REF".into();
    let expected = append(&first, &mut history, next, 2);
    let entry = history.pop().expect("second");
    let updated = accept(original_layout, entry.clone(), &history, false).expect("upgrade");
    assert!(decode::<Register>(&updated).expect("upgraded") == expected);
    assert!(std::panic::catch_unwind(|| accept(&old[..81], entry, &history, false)).is_err());
}
