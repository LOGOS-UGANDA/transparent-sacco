//! Connect the reporting calculation to the actual private payment register.
//! A proposal may supply history, but it cannot create payments.
use super::{digest, encode, Error, Head, Outcome, Register, Request};
use crate::transition::register::{load, MAX_BYTES};
use borsh::{BorshDeserialize, BorshSerialize};

#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Position {
    pub through: [u64; 4],
    pub numbers: [u64; 4],
    pub month: String,
    pub network: Head,
    pub frozen: Option<Head>,
    pub cutoff: [u64; 4],
}

impl Register {
    #[must_use]
    pub fn position(&self) -> Option<&Position> {
        self.reporting.as_deref()
    }

    fn lengths(&self) -> [u64; 4] {
        [
            self.counts[0],
            self.counts[1],
            self.disbursements.count,
            self.repayments.count,
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Advance {
    sacco: crate::AccountId,
    history: Head,
    before: Position,
    after: Position,
    replace: Option<Head>,
    resume_after: Option<String>,
}

impl Request {
    /// The frozen book is supplied again at settlement. A new freeze with the
    /// current private position can replace a stale review but cannot move money.
    pub fn ledger_review(mut self) -> Result<(Advance, Outcome), Error> {
        let saved = self.private.book.reporting.take();
        let replace = if self.settle {
            None
        } else {
            saved.as_ref().and_then(|p| p.frozen)
        };
        let before = Position {
            through: self.private.through,
            numbers: self.private.numbers,
            month: self.public.month.clone(),
            network: self.public.network,
            frozen: self.private.frozen,
            cutoff: if self.settle {
                self.private.book.lengths()
            } else {
                [0; 4]
            },
        };
        let out = self.evaluate()?;
        // A public snapshot may have closed the pending month while a
        // review was outstanding. Only a fresh freeze may carry it forward,
        // and only to the month immediately after that verified snapshot.
        let resume_after = self
            .public
            .sacco
            .period_labels
            .iter()
            .max()
            .filter(|label| {
                !self.settle && super::following(label).as_ref() == Ok(&self.public.month)
            })
            .cloned();
        let after = Position {
            through: out.private.through,
            numbers: out.private.numbers,
            month: out.public.month.clone(),
            network: out.public.network,
            frozen: out.private.frozen,
            cutoff: if self.settle {
                [0; 4]
            } else {
                out.private.book.lengths()
            },
        };
        let change = Advance {
            sacco: self.sacco(),
            history: digest(&encode(&out.private.book)),
            before,
            after,
            replace,
            resume_after,
        };
        Ok((change, out))
    }
}

impl Advance {
    /// Final authority is the authorized private account, never the request.
    #[must_use]
    pub fn apply(self, pre: &[u8]) -> Vec<u8> {
        let mut live = load(pre, self.sacco, false);
        let saved = live.reporting.take();
        assert!(
            live.sacco == self.sacco && digest(&encode(&live)) == self.history,
            "Reporting history mismatch"
        );
        match saved {
            None => assert!(
                self.before.through == [0; 4]
                    && self.before.numbers == [0; 4]
                    && self.before.frozen.is_none()
                    && self.replace.is_none(),
                "First review must freeze from zero"
            ),
            Some(mut old) => {
                if self
                    .resume_after
                    .as_ref()
                    .is_some_and(|last| &old.month <= last)
                {
                    old.month.clone_from(&self.before.month);
                }
                if let Some(expected) = self.replace {
                    assert!(
                        old.frozen == Some(expected) && self.after.frozen != old.frozen,
                        "Stale replacement"
                    );
                    old.frozen = None;
                    old.cutoff = [0; 4];
                }
                assert!(*old == self.before, "Reporting position changed");
            }
        }
        live.reporting = Some(Box::new(self.after));
        let bytes = encode(&live);
        assert!(
            bytes.len() <= MAX_BYTES,
            "Reporting register exceeds shard budget"
        );
        bytes
    }
}
