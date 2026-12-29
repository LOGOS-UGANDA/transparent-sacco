use super::*;
use sacco_ledger_core::{
    transition::register::{
        anchor_id,
        savings::{
            checkpoint::approval::{Evidence, Participants},
            grouped::{slot, Private, Public, Request, KINDS},
        },
        DisbursementEntry, Register, RepaymentEntry, Transfer,
    },
    DepositType,
};

pub fn call(b: &Request) -> Instruction {
    Instruction::PublishGroupedTotals {
        private_v1: encode(b),
    }
}

pub fn roles(b: &Request) -> Vec<AccountMeta> {
    let mut list = vec![
        meta(b.register.id()),
        unsigned(anchor_id(PROGRAM, b.sacco())),
        unsigned(b.sacco()),
    ];
    for (i, kind) in KINDS.into_iter().enumerate() {
        list.push(unsigned(slot(
            PROGRAM,
            b.sacco(),
            kind,
            b.public.numbers[i] + 1,
        )));
    }
    list.extend([meta(b.people.preparer), meta(b.people.reviewer)]);
    list
}

pub fn start() -> (Ledger, Request) {
    let mut ledger = Ledger::new();
    let sacco = verified_sacco(&mut ledger);
    let request = Request {
        program: PROGRAM,
        register: descriptor(9),
        private: Private {
            book: Register::new(sacco),
            through: [0; 4],
            numbers: [0; 4],
            frozen: None,
        },
        public: Public {
            sacco: ledger.sacco(sacco),
            month: "2027-01".into(),
            numbers: [0; 4],
            network: [1; 32],
        },
        people: Participants {
            preparer: aid(2),
            reviewer: aid(250),
        },
        evidence: Evidence {
            network: [1; 32],
            policy: 1,
            reconciled_statements: [2; 32],
            disclosure_review: [3; 32],
            statements_matched: true,
            safe_to_disclose: true,
            distinct_people_verified: true,
            unresolved_disputes: false,
            salt: [4; 32],
        },
        deposits: vec![],
        disbursements: vec![],
        repayments: vec![],
        cleared: [true; 4],
        settle: false,
    };
    (ledger, request)
}

pub fn deposit(ledger: &mut Ledger, b: &mut Request, n: u8, kind: DepositType) {
    let mut ctx = context(n + 60);
    ctx.accounts[0] = descriptor(20 + n % 5);
    let member = ctx.accounts[0].id();
    if ledger.raw(member).is_empty() {
        ledger.seed_legacy_member(member, member);
    }
    ctx.enroll = b.deposits.is_empty();
    ctx.expected = 1 + b
        .deposits
        .iter()
        .filter(|e| e.request.payment.deposit_type == kind)
        .count() as u64;
    ctx.history = b.deposits.clone();
    ledger.execute(
        &super::roles(&ctx),
        Instruction::RecordDeposit {
            private_v1: encode(&ctx),
            member,
            amount: 100_000,
            deposit_type: kind,
            reference: format!("BANK-{n}"),
        },
    );
    b.deposits.push(
        ledger
            .decode(ctx.accounts[1].id())
            .expect("accepted receipt"),
    );
}

/// Full settlement shape for IDL checks. The sequencer tests exercise the
/// actual register and both reporting steps separately.
pub fn all_reports() -> Request {
    let (mut ledger, mut b) = start();
    for n in 0..5u8 {
        deposit(&mut ledger, &mut b, n, DepositType::Savings);
        deposit(&mut ledger, &mut b, n + 5, DepositType::ShareCapital);
        let member = descriptor(n + 20).id();
        let loan = aid(n + 100);
        let category_number = u64::from(n) + 1;
        b.disbursements.push(DisbursementEntry {
            sacco: aid(1),
            member,
            loan,
            category_number,
            receipt: aid(n + 110),
            recorder: aid(2),
            transfer: Transfer {
                request_id: [n + 120; 32],
                provider: "BANK".into(),
                destination: "BORROWER".into(),
                reference: format!("OUT-{n}"),
                principal: 100_000,
            },
        });
        b.repayments.push(RepaymentEntry {
            sacco: aid(1),
            member,
            loan,
            category_number,
            receipt: aid(n + 130),
            recorder: aid(2),
            request_id: [n + 140; 32],
            provider: "BANK".into(),
            destination: "COOP".into(),
            reference: format!("IN-{n}"),
            amount: 20_000,
        });
    }
    b.private = b.evaluate().expect("full freeze").private;
    b.settle = true;
    b
}
