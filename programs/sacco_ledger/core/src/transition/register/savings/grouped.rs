//! Four-category reporting with one cutoff and separate release positions.
pub mod ledger;
use super::{
    category_review,
    checkpoint::{
        approval::{publication::report_id, Evidence, Participants},
        Head,
    },
    verify, Entry, Error, Opening, Register, RepaymentEntry, Review, MAX_ENTRIES,
};
use crate::{
    codec::encode,
    is_approver, is_valid_period_label,
    transition::register::{anchor_id, digest, Decision, PrivateAccount},
    AccountId, DepositType, Sacco,
};
use borsh::{BorshDeserialize, BorshSerialize};

mod loans;
use crate::transition::register::DisbursementEntry;

#[derive(Clone, Copy, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub enum Category {
    Savings,
    Shares,
    Disbursed,
    Repaid,
}

pub const KINDS: [Category; 4] = [
    Category::Savings,
    Category::Shares,
    Category::Disbursed,
    Category::Repaid,
];

impl Public {
    fn aligned(&self) -> Result<(), Error> {
        if self.numbers[2] != self.numbers[3]
            || self.sacco.total_loans_repaid > self.sacco.total_loans_disbursed
        {
            return Err(Error::InvalidOpening);
        }
        Ok(())
    }
}
/// Both arrays follow KINDS. Only the guest may install a successor.
#[derive(Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Private {
    pub book: Register,
    pub through: [u64; 4],
    pub numbers: [u64; 4],
    pub frozen: Option<Head>,
}

#[derive(Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Public {
    pub sacco: Sacco,
    pub numbers: [u64; 4],
    pub month: String,
    pub network: Head,
}

/// Never publish this input. The host obtains the evidence, random salt and
/// per-category disclosure clearances privately from the two reviewers.
#[derive(Clone, BorshSerialize, BorshDeserialize)]
pub struct Request {
    pub program: AccountId,
    pub register: PrivateAccount,
    pub private: Private,
    pub public: Public,
    pub deposits: Vec<Entry>,
    pub disbursements: Vec<DisbursementEntry>,
    pub repayments: Vec<RepaymentEntry>,
    pub people: Participants,
    pub evidence: Evidence,
    pub cleared: [bool; 4],
    pub settle: bool,
}

#[derive(Clone, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Report {
    pub sacco: AccountId,
    pub category: Category,
    pub number: u64,
    pub previous: Option<AccountId>,
    pub month: String,
    pub policy: u32,
    pub increase: u128,
    pub closing: u128,
    pub approval: Head,
}

pub struct Outcome {
    pub private: Private,
    pub public: Public,
    pub reports: [Option<Report>; 4],
}

/// Complete public SACCO effect. An absent increase is identical for a
/// withheld category and one with no qualifying activity.
#[derive(BorshSerialize, BorshDeserialize)]
pub struct Update {
    pub opening: Head,
    pub settle: bool,
    pub increases: [Option<u128>; 4],
}

impl Update {
    pub fn apply(&self, mut live: Public) -> Result<Public, Error> {
        live.aligned()?;
        if digest(&encode(&live)) != self.opening
            || (self.increases[2].is_some() != self.increases[3].is_some())
        {
            return Err(Error::InvalidOpening);
        }
        for (i, amount) in self.increases.into_iter().enumerate() {
            if let Some(amount) = amount {
                if !self.settle || amount == 0 {
                    return Err(Error::InvalidOpening);
                }
                let total = match KINDS[i] {
                    Category::Savings => &mut live.sacco.total_deposits_savings,
                    Category::Disbursed => &mut live.sacco.total_loans_disbursed,
                    Category::Repaid => &mut live.sacco.total_loans_repaid,
                    Category::Shares => &mut live.sacco.total_deposits_share_capital,
                };
                *total = total.checked_add(amount).ok_or(Error::Overflow)?;
                live.numbers[i] = live.numbers[i].checked_add(1).ok_or(Error::Overflow)?;
            }
        }
        if self.settle {
            live.month = following(&live.month)?;
        }
        live.aligned()?;
        Ok(live)
    }
}

#[must_use]
pub fn slot(program: AccountId, sacco: AccountId, kind: Category, number: u64) -> AccountId {
    if kind == Category::Savings {
        return report_id(program, sacco, number);
    }
    let seed = if kind == Category::Shares {
        digest(&encode(&(b"sacco/shares/release/v1", sacco, number)))
    } else {
        digest(&encode(&(b"sacco/loans/release/v1", kind, sacco, number)))
    };
    AccountId::for_public_pda(&program, &nssa_core::program::PdaSeed::new(seed))
}

fn following(month: &str) -> Result<String, Error> {
    if !is_valid_period_label(month) {
        return Err(Error::InvalidCheckpoint);
    }
    let year = month[..4]
        .parse::<u16>()
        .map_err(|_| Error::InvalidCheckpoint)?;
    let m = month[5..]
        .parse::<u8>()
        .map_err(|_| Error::InvalidCheckpoint)?;
    match (year, m) {
        (9999, 12) => Err(Error::Overflow),
        (_, 12) => Ok(format!("{:04}-01", year + 1)),
        _ => Ok(format!("{year:04}-{:02}", m + 1)),
    }
}

impl Request {
    #[must_use]
    pub fn sacco(&self) -> AccountId {
        self.private.book.sacco
    }
    /// Apply the same canonical acceptance checks as individual deposits.
    /// Never replace an existing prefix or change the other register streams.
    fn extend(&self) -> Result<(Register, usize), Error> {
        if self
            .deposits
            .len()
            .saturating_add(self.repayments.len())
            .saturating_add(self.disbursements.len())
            > MAX_ENTRIES
        {
            return Err(Error::Capacity);
        }
        let mut book = self.private.book.clone();
        let start = book.counts[0]
            .checked_add(book.counts[1])
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(Error::InvalidHistory)?;
        let prior_repayments = self
            .repayments
            .get(..usize::try_from(book.repayments.count).map_err(|_| Error::InvalidHistory)?)
            .ok_or(Error::InvalidHistory)?;
        verify(
            &book,
            self.deposits.get(..start).ok_or(Error::InvalidHistory)?,
            prior_repayments,
        )?;
        let history: Vec<_> = self.deposits.iter().map(Entry::acceptance).collect();
        for (i, accepted) in history.iter().enumerate().skip(start) {
            let Ok(Decision::Append {
                register,
                entry: stored,
            }) = book.check(
                &history[..i],
                accepted.request.clone(),
                accepted.category_number,
            )
            else {
                return Err(Error::InvalidHistory);
            };
            if stored.as_ref() != accepted {
                return Err(Error::InvalidHistory);
            }
            book = register;
        }
        self.extend_loans(&mut book)?;
        Ok((book, start))
    }

    /// Recompute the same frozen group at both stages. Settlement can include
    /// later deposits in the live register but never in the approved increases.
    pub fn evaluate(&self) -> Result<Outcome, Error> {
        let public = &self.public;
        let s = &public.sacco;
        let id = self.private.book.sacco;
        let register = self.register.id();
        let Participants { preparer, reviewer } = self.people;
        let anchor = anchor_id(self.program, id);
        if !s.is_active
            || !s.is_verified
            || preparer == reviewer
            || [id, anchor].contains(&register)
            || [preparer, reviewer].iter().any(|p| {
                [id, register, anchor].contains(p)
                    || !is_approver(s, p)
                    || s.supervisory_committee.contains(p)
            })
        {
            return Err(Error::Unauthorized);
        }
        let e = &self.evidence;
        if e.policy != 1
            || e.network != public.network
            || e.network == [0; 32]
            || e.salt == [0; 32]
            || e.reconciled_statements == [0; 32]
            || e.disclosure_review == [0; 32]
            || !e.distinct_people_verified
            || !e.statements_matched
            || e.unresolved_disputes
        {
            return Err(Error::NotEligible);
        }
        if self.private.numbers != public.numbers
            || self.private.frozen.is_some() != self.settle
            || s.period_labels.iter().any(|m| m >= &public.month)
        {
            return Err(Error::InvalidCheckpoint);
        }
        let next_month = following(&public.month)?;
        public.aligned()?;
        let (live, start) = self.extend()?;
        let (frozen, rows) = if self.settle {
            (&self.private.book, &self.deposits[..start])
        } else {
            (&live, self.deposits.as_slice())
        };
        let binding = digest(&encode(&(
            b"sacco/grouped/review/v3",
            self.program,
            register,
            public,
            frozen,
            self.private.through,
            self.people,
            e,
            self.cleared,
        )));
        if self.private.frozen.is_some_and(|saved| saved != binding) {
            return Err(Error::InvalidCheckpoint);
        }
        let mut out = Outcome {
            private: self.private.clone(),
            public: public.clone(),
            reports: [None, None, None, None],
        };
        self.release_pair(frozen, binding, &mut out)?;
        {
            let totals = [s.total_deposits_savings, s.total_deposits_share_capital];
            for (i, kind) in [DepositType::Savings, DepositType::ShareCapital]
                .into_iter()
                .enumerate()
            {
                let through = self.private.through[i];
                let n = public.numbers[i];
                if through > frozen.counts[i] || n > through || (n == 0) != (through == 0) {
                    return Err(Error::InvalidOpening);
                }
                let opening = Opening {
                    sacco: id,
                    through,
                    reported: totals[i],
                };
                let Review::Candidate { increase, closing } = category_review(opening, rows, kind)?
                else {
                    continue;
                };
                // No overall figure exists. A failed joint review blocks all releases.
                if !self.cleared[i] || !e.safe_to_disclose {
                    continue;
                }
                if rows.iter().any(|r| {
                    r.category_number > through
                        && r.request.payment.deposit_type == kind
                        && r.request.payment.recorded_by == reviewer
                }) {
                    return Err(Error::Unauthorized);
                }
                let number = n.checked_add(1).ok_or(Error::Overflow)?;
                if !self.settle {
                    continue;
                }
                out.reports[i] = Some(Report {
                    sacco: id,
                    category: KINDS[i],
                    number,
                    previous: (n > 0).then(|| slot(self.program, id, KINDS[i], n)),
                    month: public.month.clone(),
                    policy: e.policy,
                    increase,
                    closing,
                    approval: binding,
                });
                out.private.through[i] = frozen.counts[i];
                out.private.numbers[i] = number;
                out.public.numbers[i] = number;
                match kind {
                    DepositType::Savings => out.public.sacco.total_deposits_savings = closing,
                    DepositType::ShareCapital => {
                        out.public.sacco.total_deposits_share_capital = closing
                    }
                }
            }
        }
        out.private.book = live;
        out.private.frozen = (!self.settle).then_some(binding);
        if self.settle {
            out.public.month = next_month;
        }
        Ok(out)
    }
}
