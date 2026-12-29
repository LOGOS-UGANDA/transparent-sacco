//! Paired principal reporting in the isolated local guest.
use super::super::review_amounts;
use super::{
    slot, verify, Error, Head, Opening, Outcome, Register, Report, Request, Review, KINDS,
};
use crate::transition::register::MAX_BYTES;
use std::collections::{BTreeMap, BTreeSet};

impl Request {
    // Simulate new accepted receipts in the fixture. Both existing prefixes must
    // match the private account before extending either chain.
    pub(super) fn extend_loans(&self, book: &mut Register) -> Result<(), Error> {
        let d = &self.disbursements;
        let r = &self.repayments;

        let nd = usize::try_from(book.disbursements.count).map_err(|_| Error::InvalidHistory)?;
        let nr = usize::try_from(book.repayments.count).map_err(|_| Error::InvalidHistory)?;
        if !book.matches_disbursements(d.get(..nd).ok_or(Error::InvalidHistory)?) {
            return Err(Error::InvalidHistory);
        }
        verify(
            book,
            &self.deposits,
            r.get(..nr).ok_or(Error::InvalidHistory)?,
        )?;
        let mut loans = BTreeMap::new();
        let mut receipts = BTreeSet::new();
        let mut requests = BTreeSet::new();
        let mut sources = BTreeSet::new();
        for deposit in &self.deposits {
            let a = &deposit.request;
            receipts.insert(a.receipt);
            requests.insert(a.id);
            sources.insert((&a.provider, &a.destination, &a.payment.reference));
        }
        for (i, a) in d.iter().enumerate() {
            let t = &a.transfer;
            if t.principal == 0
                || t.request_id == [0; 32]
                || [&t.provider, &t.destination, &t.reference].iter().any(|v| {
                    v.is_empty() || v.len() > MAX_BYTES || !v.bytes().all(|b| b.is_ascii_graphic())
                })
                || t.provider.bytes().any(|b| b.is_ascii_lowercase())
                || !receipts.insert(a.receipt)
                || !requests.insert(t.request_id)
                || !sources.insert((&t.provider, &t.destination, &t.reference))
                || loans.insert(a.loan, (a.member, t.principal, i)).is_some()
            {
                return Err(Error::InvalidHistory);
            }
            if i >= nd {
                book.disbursements.tip = a.link(book.disbursements.tip);
                book.disbursements.count += 1;
            }
        }
        if !book.matches_disbursements(d) {
            return Err(Error::InvalidHistory);
        }
        for (i, a) in r.iter().enumerate() {
            let (member, remaining, index) = loans.get_mut(&a.loan).ok_or(Error::InvalidHistory)?;
            if *member != a.member
                || (i < nr && *index >= nd)
                || (a.category_number <= self.private.through[3]
                    && *index as u64 >= self.private.through[2])
                || !receipts.insert(a.receipt)
                || !requests.insert(a.request_id)
                || !sources.insert((&a.provider, &a.destination, &a.reference))
                || [&a.provider, &a.destination, &a.reference]
                    .iter()
                    .any(|v| v.len() > MAX_BYTES)
            {
                return Err(Error::InvalidHistory);
            }
            *remaining = remaining
                .checked_sub(a.amount)
                .ok_or(Error::InvalidHistory)?;
            if i >= nr {
                book.repayments.tip = a.link(book.repayments.tip);
                book.repayments.count += 1;
            }
        }
        verify(book, &self.deposits, r)?;
        Ok(())
    }

    pub(super) fn release_pair(
        &self,
        frozen: &Register,
        binding: Head,
        out: &mut Outcome,
    ) -> Result<(), Error> {
        let p = &self.public;
        let totals = [p.sacco.total_loans_disbursed, p.sacco.total_loans_repaid];
        let counts = [frozen.disbursements.count, frozen.repayments.count];
        let through = &self.private.through[2..];
        let n = p.numbers[2];
        for i in 0..2 {
            if through[i] > counts[i] || n > through[i] || (n == 0) != (through[i] == 0) {
                return Err(Error::InvalidOpening);
            }
        }
        let opening = |i: usize| Opening {
            sacco: self.sacco(),
            through: through[i],
            reported: totals[i],
        };
        let d = &self.disbursements[..counts[0] as usize];
        let r = &self.repayments[..counts[1] as usize];
        let issued = review_amounts(
            opening(0),
            d.iter()
                .map(|a| (a.category_number, a.member, a.transfer.principal)),
        )?;
        let received = review_amounts(
            opening(1),
            r.iter().map(|a| (a.category_number, a.member, a.amount)),
        )?;
        let (
            Review::Candidate {
                increase: sent,
                closing: issued,
            },
            Review::Candidate {
                increase: paid,
                closing: received,
            },
        ) = (issued, received)
        else {
            return Ok(());
        };
        if !self.evidence.safe_to_disclose || self.cleared[2..] != [true, true] {
            return Ok(());
        }
        if d[through[0] as usize..]
            .iter()
            .any(|a| a.recorder == self.people.reviewer)
            || r[through[1] as usize..]
                .iter()
                .any(|a| a.recorder == self.people.reviewer)
        {
            return Err(Error::Unauthorized);
        }
        issued.checked_sub(received).ok_or(Error::InvalidOpening)?;
        let number = n.checked_add(1).ok_or(Error::Overflow)?;
        if !self.settle {
            return Ok(());
        }
        for (i, category) in KINDS[2..].iter().copied().enumerate() {
            out.reports[i + 2] = Some(Report {
                sacco: self.sacco(),
                category,
                number,
                previous: (n > 0).then(|| slot(self.program, self.sacco(), category, n)),
                month: p.month.clone(),
                policy: self.evidence.policy,
                increase: [sent, paid][i],
                closing: [issued, received][i],
                approval: binding,
            });
        }
        out.public.sacco.total_loans_disbursed = issued;
        out.public.sacco.total_loans_repaid = received;
        out.private.through[2..].copy_from_slice(&counts);
        out.private.numbers[2..].fill(number);
        out.public.numbers[2..].fill(number);
        Ok(())
    }
}
