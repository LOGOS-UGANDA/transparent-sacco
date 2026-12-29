//! Local supervised reads. The trusted wallet selects an approved account and
//! its current finalized note. No transaction, update secret or wallet handle
//! crosses this interface. All inputs and results must remain private.
use lee::{PublicKey, Signature};
pub mod session;
use nssa_core::{account::Account, Commitment, PrivateAction};
use sacco_ledger_core::{
    codec::{decode, encode},
    transition::register::{digest, DisbursementEntry, Entry, RepaymentEntry},
    AccountId, DepositType, Loan, LoanStatus, Member, Sacco,
};

#[derive(Clone, Copy, borsh::BorshSerialize)]
pub enum Kind {
    Member,
    Deposit,
    Loan,
    Disbursement,
    Repayment,
}

/// The auditor gets only the fields required for a financial check.
/// Deliberately no Debug, serialization, wallet access or signing interface.
pub enum Record {
    Balances {
        savings: u128,
        shares: u128,
    },
    Deposit {
        category: DepositType,
        amount: u128,
        confirmed: bool,
    },
    Loan {
        principal: u128,
        repaid: u128,
        status: LoanStatus,
    },
    Disbursement {
        principal: u128,
    },
    Repayment {
        amount: u128,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Denied,
    Missing,
    Inconsistent,
}

/// A private, wallet-controlled selection. Never deserialize this from a
/// reader request. The host must source the current commitment independently
/// of the candidate notes and check the live committee before every read.
pub struct Selection {
    pub program: AccountId,
    pub sacco: AccountId,
    pub member: AccountId,
    pub account: AccountId,
    pub kind: Kind,
    pub supervisor: AccountId,
    pub current: Head,
}

/// Pin the exact wallet-verified action as well as the state. Rewrites of
/// unchanged account data may share a commitment but have distinct ciphertext.
#[derive(Clone, PartialEq, Eq, borsh::BorshSerialize)]
pub struct Head {
    commitment: Commitment,
    action: [u8; 32],
}

impl Head {
    #[must_use]
    pub fn from_verified(action: &PrivateAction) -> Self {
        Self {
            commitment: action.commitment,
            action: digest(&encode(action)),
        }
    }
}

/// A fresh, single-use challenge. The host supplies a unique unpredictable
/// nonce per session and discards outstanding requests on a head change.
pub struct Challenge {
    selection: Selection,
    nonce: [u8; 32],
}

impl Selection {
    fn permitted(&self, live: &Sacco) -> bool {
        live.is_active
            && live.is_verified
            && live.supervisory_committee.contains(&self.supervisor)
            && !live.approvers.contains(&self.supervisor)
            && live.admin != self.supervisor
            && live.treasury != self.supervisor
    }

    pub fn challenge(self, nonce: [u8; 32]) -> Result<Challenge, Error> {
        if nonce == [0; 32] {
            return Err(Error::Denied);
        }
        Ok(Challenge {
            selection: self,
            nonce,
        })
    }
}

impl Challenge {
    /// Sign only this domain-separated read request with the supervisor's
    /// own identity. This signature is not a ledger authorization.
    #[must_use]
    pub fn message(&self) -> [u8; 32] {
        let s = &self.selection;
        digest(&encode(&(
            b"sacco/auditor/read/v1",
            s.program,
            s.sacco,
            s.member,
            s.account,
            s.kind,
            s.supervisor,
            &s.current,
            self.nonce,
        )))
    }

    /// Run inside the trusted wallet. Reuse the wallet's already opened state.
    /// Give the supervisor only the returned fields, never the account or keys.
    pub fn read(
        self,
        live: &Sacco,
        latest: &Head,
        identity: &PublicKey,
        signature: &Signature,
        notes: &[PrivateAction],
        account: &Account,
    ) -> Result<Record, Error> {
        let s = &self.selection;
        if !s.permitted(live)
            || AccountId::from(identity) != s.supervisor
            || !signature.is_valid_for(&self.message(), identity)
            || latest != &s.current
        {
            return Err(Error::Denied);
        }
        s.verified_record(notes, account)
    }
}

impl Selection {
    pub(crate) fn verified_record(
        &self,
        notes: &[PrivateAction],
        account: &Account,
    ) -> Result<Record, Error> {
        let s = self;
        let latest = &s.current;
        let mut matches = notes
            .iter()
            .filter(|a| a.commitment == latest.commitment && Head::from_verified(a) == *latest);
        matches.next().ok_or(Error::Missing)?;
        if matches.next().is_some() || Commitment::new(&s.account, account) != latest.commitment {
            return Err(Error::Inconsistent);
        }
        s.project(account.data.shard(s.program).as_ref())
    }
}

impl Selection {
    fn project(&self, bytes: &[u8]) -> Result<Record, Error> {
        let invalid = |_| Error::Inconsistent;
        let check = |sacco, member| {
            if self.sacco == sacco && self.member == member {
                Ok(())
            } else {
                Err(Error::Denied)
            }
        };
        match self.kind {
            Kind::Member => {
                let m: Member = decode(bytes).map_err(invalid)?;
                check(m.sacco_id, self.account)?;
                Ok(Record::Balances {
                    savings: m.savings_balance,
                    shares: m.share_capital_balance,
                })
            }
            Kind::Deposit => {
                let entry: Entry = decode(bytes).map_err(invalid)?;
                let p = entry.request.payment;
                check(p.sacco_id, p.member_id)?;
                if entry.request.receipt != self.account {
                    return Err(Error::Inconsistent);
                }
                Ok(Record::Deposit {
                    category: p.deposit_type,
                    amount: p.amount,
                    confirmed: p.confirmed_by_member,
                })
            }
            Kind::Loan => {
                let loan: Loan = decode(bytes).map_err(invalid)?;
                check(loan.sacco_id, loan.member_id)?;
                if loan.repaid_amount > loan.principal {
                    return Err(Error::Inconsistent);
                }
                Ok(Record::Loan {
                    principal: loan.principal,
                    repaid: loan.repaid_amount,
                    status: loan.status,
                })
            }
            Kind::Disbursement => {
                let entry: DisbursementEntry = decode(bytes).map_err(invalid)?;
                check(entry.sacco, entry.member)?;
                if entry.receipt != self.account {
                    return Err(Error::Inconsistent);
                }
                Ok(Record::Disbursement {
                    principal: entry.transfer.principal,
                })
            }
            Kind::Repayment => {
                let entry: RepaymentEntry = decode(bytes).map_err(invalid)?;
                check(entry.sacco, entry.member)?;
                if entry.receipt != self.account {
                    return Err(Error::Inconsistent);
                }
                Ok(Record::Repayment {
                    amount: entry.amount,
                })
            }
        }
    }
}
