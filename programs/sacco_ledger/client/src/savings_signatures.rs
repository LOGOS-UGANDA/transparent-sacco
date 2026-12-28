//! Local-only verification for a private savings report. No wallet access,
//! public instruction encoding or transaction submission.
use lee::{PublicKey, Signature};
use sacco_ledger_core::{
    transition::register::savings::checkpoint::{approval::Report, Head},
    AccountId,
};

/// Keep this pair privately with the signed preview and reconciliation evidence.
#[derive(borsh::BorshSerialize, borsh::BorshDeserialize)]
pub struct SavingsSignatures {
    pub preparer: (PublicKey, Signature),
    pub reviewer: (PublicKey, Signature),
}

impl SavingsSignatures {
    /// Verify the exact role messages and derive the signer IDs from the keys.
    /// A host must also run the ledger's live eligibility and evidence checks.
    #[must_use]
    pub fn verify(&self, report: &Report) -> bool {
        let people = report.participants;
        people.preparer != people.reviewer
            && self.signed_by(people.preparer, report.preparer_message())
            && self.signed_by(people.reviewer, report.reviewer_message())
    }

    #[must_use]
    pub fn signed_by(&self, signer: AccountId, message: Head) -> bool {
        [&self.preparer, &self.reviewer]
            .into_iter()
            .any(|(key, signature)| {
                AccountId::from(key) == signer && signature.is_valid_for(&message, key)
            })
    }
}
