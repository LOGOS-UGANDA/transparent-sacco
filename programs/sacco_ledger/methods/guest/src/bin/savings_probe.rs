//! Isolated synthetic LEZ experiment. Never deploy or route through the wallet.
//! Genesis supplies the approved private head, the schedule and the network.
#![no_main]
use nssa_core::program::{Plan, PlanInput};
use sacco_ledger_program::core::{
    codec::{decode, encode},
    transition::register::{
        anchor_id, commitment, digest,
        savings::{
            checkpoint::{
                approval::{
                    approved_successor, preview,
                    publication::{report_id, Release},
                    ApprovalLedger, Evidence, Report,
                },
                carry, freeze, review, Head, HoldReason, Ledger, Record, Scope,
            },
            Error, Review,
        },
        Decision, Entry, PrivateAccount, Register, RepaymentEntry,
    },
    AccountId, Sacco,
};
risc0_zkvm::guest::entry!(main);
fn main() {
    nssa_core::program::run_program(plan, apply);
}

type Request = (
    PrivateAccount,
    Register,
    Vec<u8>,
    Sacco,
    // Public position and schedule, with a private approval only for a release.
    (u64, String, Head, Option<Report>),
    Vec<Entry>,
    Vec<RepaymentEntry>,
    u64,
    // Prior settled register, protected checkpoint copy and deposit prefix length.
    Option<(Register, Vec<u8>, u64)>,
);
type Effect = (u8, Vec<u8>);

// Inputs used during planning are untrusted. Apply compares the complete
// expected opening on each shard to its actual state before accepting any write.
struct Snapshot<'a> {
    scope: Scope,
    request: &'a Request,
    preparer: AccountId,
    checkpoint: Vec<u8>,
}

impl Ledger for Snapshot<'_> {
    fn scope(&self) -> Scope {
        self.scope
    }
    fn shard(&self, id: AccountId) -> Vec<u8> {
        let s = self.scope;
        if id == s.sacco {
            encode(&self.request.3)
        } else if id == s.register {
            encode(&self.request.1)
        } else {
            assert!(id == anchor_id(s.program, s.sacco), "unexpected account");
            commitment(s.sacco, s.register).to_vec()
        }
    }
    // The planner checks these actual authorizations before constructing this view.
    fn authorized(&self, id: AccountId) -> bool {
        id == self.scope.register || id == self.preparer
    }
    fn report_number(&self) -> u64 {
        self.request.4 .0
    }
    fn settled_version(&self) -> u64 {
        self.request.7
    }
    fn scheduled_month(&self) -> Option<&str> {
        Some(&self.request.4 .1)
    }
    fn checkpoint_head(&self) -> Option<Head> {
        Some(digest(&self.checkpoint))
    }
    fn checkpoint_bytes(&self, head: Head) -> Option<Vec<u8>> {
        (self.checkpoint_head() == Some(head)).then(|| self.checkpoint.clone())
    }
    fn commit_checkpoint(&mut self, expected: Head, next: Record) -> Result<(), Error> {
        if self.checkpoint_head() != Some(expected) {
            return Err(Error::InvalidCheckpoint);
        }
        self.checkpoint = next.bytes().to_vec();
        Ok(())
    }
}
impl ApprovalLedger for Snapshot<'_> {
    fn evidence(&self, _: Head, _: AccountId) -> Option<Evidence> {
        self.request.4 .3.as_ref().map(|r| r.evidence.clone())
    }
    // No host signature oracle in the guest. LEZ verifies both message signatures.
    fn signed_by(&self, _: AccountId, _: Head) -> bool {
        false
    }
}

fn plan(input: &PlanInput, request: Request) -> Plan {
    assert!(input.caller_account_id.is_none());
    let [book, anchor, public, slot, first, second] = input.accounts.as_slice() else {
        panic!("six accounts required")
    };
    let program = input.self_account_id;
    for (i, a) in input.accounts.iter().enumerate() {
        assert!(a.program_account_id == program, "wrong program");
        assert!(input.accounts[..i]
            .iter()
            .all(|b| b.account_id != a.account_id));
    }
    let (prior, ref month, network, ref proposal) = request.4;
    let number = prior.checked_add(1).expect("sequence");
    let sacco = public.account_id;
    let register = request.0.id();
    assert!(
        book.account_id == register
            && anchor.account_id == anchor_id(program, sacco)
            && slot.account_id == report_id(program, sacco, number),
        "unexpected reporting accounts"
    );
    assert!(
        book.is_authorized
            && first.is_authorized
            && second.is_authorized
            && !public.is_authorized
            && !anchor.is_authorized
            && !slot.is_authorized,
        "missing approval or private authority"
    );
    for party in [first, second] {
        assert!(
            sacco_ledger_program::core::is_approver(&request.3, &party.account_id)
                && !request.3.supervisory_committee.contains(&party.account_id),
            "invalid committee"
        );
    }
    let mut snapshot = Snapshot {
        scope: Scope {
            program,
            sacco,
            register,
        },
        request: &request,
        preparer: first.account_id,
        checkpoint: request.2.clone(),
    };
    let opening = digest(&encode(&(&request.3, prior, month, network)));
    let mut p = Plan::new(input);
    let successor = proposal.as_ref().map(|report| {
        assert!(
            report.sacco == sacco
                && report.next_report == number
                && &report.month == month
                && report.evidence.network == network
                && first.account_id == report.participants.preparer
                && second.account_id == report.participants.reviewer,
            "wrong proposal"
        );
        approved_successor(&snapshot, report, &request.5, &request.6).expect("approved history")
    });
    // Genesis alone is pre-approved. Later reviews must be reproducible from
    // the last settled checkpoint and the exact live book, including late rows.
    let before = match (&request.8, prior) {
        (None, 0) if proposal.is_some() => {
            digest(&encode(&(&request.1, digest(&request.2), prior, request.7)))
        }
        (Some((old, bytes, count)), _) => {
            let start = usize::try_from(*count).expect("prefix length");
            let rows = &request.5;
            assert!(start <= rows.len(), "incomplete history");
            let mut rebuilt = old.clone();
            for (i, row) in rows.iter().enumerate().skip(start) {
                let Ok(Decision::Append { register, entry }) =
                    rebuilt.check(&rows[..i], row.request.clone(), row.category_number)
                else {
                    panic!("history diverged")
                };
                assert!(entry.as_ref() == row, "invalid acceptance");
                rebuilt = register;
            }
            assert!(rebuilt == request.1, "unexpected book");
            snapshot.checkpoint = bytes.clone();
            let version = freeze(&mut snapshot, first.account_id, rows, &request.6)
                .expect("previous position");
            let before = digest(&encode(&(old, digest(bytes), prior, request.7)));
            if let Some(report) = proposal {
                let rebuilt_report =
                    preview(&snapshot, report.participants, version, rows, &request.6)
                        .expect("next review");
                assert!(
                    rebuilt_report == *report,
                    "approval does not extend settled checkpoint"
                );
            } else {
                // No new rows can still mean a pending group. Review the full backlog.
                let reason =
                    match review(&mut snapshot, first.account_id, version, rows, &request.6)
                        .expect("monthly review")
                    {
                        Review::NoNewSavings => HoldReason::NoActivity,
                        Review::Hold => HoldReason::Privacy,
                        Review::Candidate { .. } => {
                            panic!("eligible group requires separate review")
                        }
                    };
                carry(
                    &mut snapshot,
                    first.account_id,
                    version,
                    reason,
                    rows,
                    &request.6,
                )
                .expect("carry pending group");
                let head = digest(&snapshot.checkpoint);
                assert!(snapshot.checkpoint == request.2, "incorrect recovery copy");
                // Both cases emit exactly the same public actions. No report slot write.
                p.effect(
                    book,
                    &(0u8, encode(&(before, &request.1, head, prior, request.7))),
                );
                p.effect(anchor, &(1u8, commitment(sacco, register).to_vec()));
                p.effect(public, &(4u8, encode(&opening)));
                return p;
            }
            before
        }
        _ => panic!("missing or unexpected opening"),
    };
    let report = proposal.as_ref().expect("release");
    let successor = successor.expect("approved successor");
    let release = Release {
        sacco,
        number: report.next_report,
        previous: (prior > 0).then(|| report_id(program, sacco, prior)),
        month: report.month.clone(),
        policy: report.evidence.policy,
        increase: report.increase,
        closing: report.closing,
        approval: report.binding(),
    };
    p.effect(
        book,
        &(
            0u8,
            encode(&(
                before,
                &request.1,
                successor.head(),
                report.next_report,
                report.version,
            )),
        ),
    );
    p.effect(anchor, &(1u8, commitment(sacco, register).to_vec()));
    p.effect(
        public,
        &(2u8, encode(&(opening, report.increase, report.closing))),
    );
    p.effect(slot, &(3u8, encode(&release)));
    p
}

fn apply((kind, data): Effect, pre: &[u8]) -> Option<Vec<u8>> {
    match kind {
        0 => {
            let (expected, book, next, number, version): (Head, Register, Head, u64, u64) =
                decode(&data).expect("checkpoint");
            assert!(digest(pre) == expected, "private position changed");
            Some(encode(&(book, next, number, version)))
        }
        1 => {
            assert!(pre == data, "register binding changed");
            None
        }
        2 | 4 => {
            let (mut public, mut n, month, network): (Sacco, u64, String, Head) =
                decode(pre).expect("position");
            if kind == 2 {
                let (expected, increase, closing): (Head, u128, u128) =
                    decode(&data).expect("totals");
                assert!(digest(pre) == expected, "public position changed");
                assert!(
                    increase > 0
                        && public.total_deposits_savings.checked_add(increase) == Some(closing),
                    "invalid total"
                );
                public.total_deposits_savings = closing;
                n = n.checked_add(1).expect("sequence");
            } else {
                assert!(data == encode(&digest(pre)), "public position changed");
            }
            let (year, month) = month.split_once('-').expect("scheduled month");
            let year = year.parse::<u32>().expect("year");
            let month = month.parse::<u32>().expect("month");
            let next = if month == 12 {
                assert!(year < 9999, "calendar exhausted");
                format!("{:04}-01", year + 1)
            } else {
                format!("{year:04}-{:02}", month + 1)
            };
            Some(encode(&(public, n, next, network)))
        }
        3 => {
            assert!(pre.is_empty(), "occupied report");
            Some(data)
        }
        _ => panic!("unknown effect"),
    }
}
