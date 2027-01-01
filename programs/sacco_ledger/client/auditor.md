# What can a SACCO supervisor check?

In this local demonstration, the Supervisory Committee can check a selected record without receiving the keys that control the SACCO's accounts. The example uses invented records. The reader still needs to be connected to the live wallet and the auditor screen.

## Walk the team through one loan

A member saves UGX 100,000 and later receives a loan of UGX 200,000. The supervisor checks the deposit receipt and the loan payout separately. A savings balance and a loan balance answer different questions.

| What happens | Total principal repaid | Principal still owed |
| --- | ---: | ---: |
| The SACCO pays out the loan | UGX 0 | UGX 200,000 |
| The member repays UGX 50,000 | UGX 50,000 | UGX 150,000 |
| The member repays another UGX 150,000 | UGX 200,000 | UGX 0 |

The supervisor can check the individual repayment receipts against the loan record. After the second payment the loan reads **repaid**. If the latest record is missing, the reader stops. It must never tell the supervisor that the member still owes UGX 150,000 just because the older record is available.

## How the check works

1. The trusted wallet selects the approved member, account and current record. It opens the encrypted record once.
2. The supervisor signs a fresh request to inspect that record using their own identity. The signature applies only to the requested read.
3. The reader checks the supervisor's current committee role and signature. It checks that the record matches the approved LOGOS entry using a digital fingerprint called a commitment.
4. The reader returns the relevant amounts, deposit category, confirmation or loan status. It leaves out payment references, loan purpose, private keys and the complete account.

The ledger separately checks permissions. In the tests, a supervisory role cannot vote on a loan, disburse it or post a repayment.

## What the wallet integration checks locally

Suppose a supervisor asks to see a UGX 100,000 receipt. The wallet gives
them one minute to sign. If someone removes them from the committee during
that minute, the check fails. They cannot reuse a previous signature. If
the ledger moves to a new block, they must start a fresh check. This can
mean more retries while the ledger is busy.

The [wallet adapter](src/auditor/session.rs) uses the Rust wallet directly.
Keep one Session inside the wallet per authenticated supervisor. Use open
and complete. The lower-level begin and finish methods accept trusted
snapshots for local tests. Never expose them or their inputs to a screen.

1. The host approves the exact record and supplies a fresh session identifier,
   the independently verified finalized height and the latest action's
   fingerprint and block. Rotate the identifier on any permission change.
2. The adapter checks the wallet sync height and sequencer tip against that
   height, reads the SACCO committee, borrows the wallet's private account
   and looks for the exact action in the specified block. It checks the tip again.
3. The host refreshes the grant for completion. The adapter consumes the
   request before any network call, repeats the lookups and verifies the
   signature and record. On failure show only “Record unavailable”.
   Cancel on logout or revocation and clear any displayed results.

## What is still required for live use

The development test uses synthetic wallet snapshots and compiled ledger
outputs. It does not contact a running sequencer. The host still needs a
durable source of finalized checkpoints and the latest verified action for
each approved account. Looking up one block cannot prove that there was
no later update. Never let a supervisor supply those inputs. Keep the app
disconnected until the live grant source, signing flow and revocation checks
are tested together.

This is a wallet-assisted read. It depends on the wallet for the latest version. It does not give the committee an independent viewing key or a way to discover records that a custodian withholds. Keep records and read results confidential. Use only fictional examples in demonstrations.

## Repeat the local checks

From the `programs` workspace, run the following with the existing LEZ development environment. The second test requires `SACCO_GUEST_ELF` pointing to the compiled ledger guest. Development proofs are for testing only.

```sh
cargo test --locked -p sacco_ledger_local_client --test auditor_permissions
RISC0_DEV_MODE=1 cargo test --locked -p sacco_ledger_local_client --test private_deposit -- --ignored
```
