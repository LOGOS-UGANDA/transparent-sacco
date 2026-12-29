# Private registration, deposits and loans under test

The Basecamp app and local public client block registration, deposit recording,
confirmation, loan applications, votes, disbursements and repayments.
Keep these guards until
the private wallet and read paths work end to end.
The deployed ledger and older clients are unchanged. Use synthetic data only.

## What the wallet experiment checks

The patch targets the exact LEZ module revision in [the core flake](../flake.nix#L6).
The registration prototype takes five distinct accounts in this order.

| Account | Wallet role |
| --- | --- |
| SACCO | Public, no signature |
| New member account | Private |
| Administrator | Public signer |
| Membership list (roster) | Private |
| Roster binding address | Public, no signature |

The deposit prototype takes six distinct accounts in this order.

| Account | Wallet role |
| --- | --- |
| SACCO | Public, no signature |
| Member | Private |
| Receipt | Private |
| Recorder | Public signer |
| Register | Private |
| Binding address | Public, no signature |

The patch uses the existing private transaction sender. It refuses to replace a
missing private account with a public one. Its response omits transaction secrets.
The wallet boundary alone cannot verify the ledger program or the instruction.
The method accepts opaque instruction bytes and an ELF supplied by its caller.
Do not install this patch as a production wallet. The current flake and scaffold
still point to the original dependency.

Run the isolated test from the repository root with a writable build directory
in CARGO_TARGET_DIR. Pass the extracted module source, LOGOS Execution Zone
v0.3.1 source and the nlohmann JSON single header.

```bash
bash modules/sacco_core/privacy/test.sh "$LEZ_MODULE" "$LEZ" "$JSON_HPP"
```

The script patches a temporary copy and compiles it with the wallet FFI header,
a simulated SDK context and wallet functions. It also compiles the application's
registration, deposit, confirmation, loan application, voting, disbursement
and repayment methods. It aborts if any public request
reaches the context check. It does not submit a transaction or build Basecamp.

## Grouped reporting wallet prototype (4G-B)

Five fictional members save UGX 100,000 each. The Rust ledger test freezes
the review and checks that public savings have not changed. A sixth receipt
arrives. Settlement adds UGX 500,000 once. The ledger rejects a repeat.

Run the extended test with the same paths as above, an absolute scratch
directory in CARGO_TARGET_DIR and the Rust workspace dependencies available.

```bash
SACCO_TEST_GROUPED=1 bash modules/sacco_core/privacy/test.sh "$LEZ_MODULE" "$LEZ" "$JSON_HPP"
```

The [fixture test](../../../programs/sacco_ledger/tests/grouped_reporting.rs)
writes the nine account IDs and exact serialized instructions for both
steps to the temporary build directory. Use fictional data only. The
[wallet harness](test_wallet.cpp) checks the account IDs, program shard,
instruction bytes and roles at the simulated private sender.

| Account | Wallet request |
| --- | --- |
| Register | Private |
| Binding address, SACCO and four report addresses | Public without signatures |
| Preparer and reviewer | Two distinct public accounts marked for signing |

Two wallet errors are deliberately injected, one per step. The test checks
that the sender reports failure and releases all identities. It also checks
missing roles, a repeated signer, malformed instruction framing and that
the app blocks public dispatch. The shorter default test skips the two
Rust fixtures and still runs the public guard.

This tests routing. The helper checks the outer instruction tag and length.
It trusts the supplied program, account order and inner request. The real
ledger must verify their meaning. The simulated wallet uses a placeholder
program binary, never signs or broadcasts, and cannot demonstrate independent
control of the two signing keys, inclusion, recovery or network privacy.
Keep the patch isolated. See the [integration design](wallet-and-auditor-design.md).

## Local app and wallet connection (4G-D1)

Suppose an officer wants to check a UGX 50,000 repayment. The app can
request that check using a one-time reference. The wallet decides which
record the officer may inspect. The app can display the repayment amount.
It must reject a reply that also contains the payment reference.

This Linux pilot uses a local Unix socket between [SACCO core](../src/private_wallet.h)
and the [Rust wallet host library](../../../programs/sacco_ledger/client/src/private_bridge.rs).
It keeps the live wallet outside the public JSON instruction encoder. It
does not install the experimental LEZ patch or start a wallet automatically.

| App method | Host operation | Successful response |
| --- | --- | --- |
| inspectPrivateRecord | Inspection with a current grant and supervisor signature | One limited record |
| freezeGroupedReport | Report approved with settle false | Pending transaction |
| settleGroupedReport | Separately approved report with settle true | Pending transaction |

### Host contract

1. Run the host and app under the same trusted Linux user. Use listen in
   a fresh directory under a private runtime directory. Give the app the
   absolute socket path through SACCO_PRIVATE_SOCKET. Protect the runtime
   directory and launch environment. Close the listener and remove the
   session socket when the host ends the session.
2. Authenticate the caller separately. Create one Inspection or Report for
   the exact approved operation. Deliver its reference over an authenticated
   private channel. Treat it as a bearer credential. Never log it, put it in
   a command line or broadcast it through module events.
3. On a dedicated worker accept a connection and call serve on that object
   with the trusted WalletCore. The app sends one operation byte and 32
   random bytes, then closes its write side. The host consumes the object
   even when the request fails. A ticket expires after 60 seconds.
4. For inspection, supply the [trusted grant](../../../programs/sacco_ledger/client/auditor.md),
   confirm the scope with the supervisor before signing and refresh the
   grant after signing. Never take the wallet state from the app.
5. For reports, pin the local built-in program ID and binary. Each officer
   signs the exact request with their role. The host must check the live
   SACCO and network, durably reserve the approved action once, and reject
   concurrent or stale reservations. Store the outcome privately. Missing
   replies are uncertain. Reconcile finalized effects before retrying.
   Two valid approval signatures do not establish separate human control
   of the wallet's transaction signing keys.

### Verification and limits

From the repository root in the existing Linux build environment run
`bash modules/sacco_core/privacy/test_bridge.sh "$JSON_HPP"` with an absolute
CARGO_TARGET_DIR. The test builds the three C++ methods with a stand-in
module context. It connects them to the real Rust ticket parser and
synthetic responses. The separate main_ledger_grouped_settlement development
test checks report approvals against the compiled ledger fixture.

These checks do not run Basecamp or a sequencer. The host library still
needs a running process with a trusted grant source, signer, private ticket
delivery and durable reservation store. Without a configured host the app
returns an unavailable record or unknown report status. There is no public
fallback. Do not use real member data or claim a report has finalized.

## What happens when a member joins

The [registration planner](../../../programs/sacco_ledger/src/plan.rs#L94) requires
approval from the active SACCO's administrator and authorization for the two
private accounts. The administrator attests to the member's identity. The
ledger does not independently check who owns the supplied identity. A person
using two different identifiers still needs a real-world identity check.

The new member starts with zero balances and no loans. A separate private
[roster](../../../programs/sacco_ledger/core/src/transition/roster.rs) keeps the
member count and a fingerprint of all identities in joining order. This lets
the ledger reject the same identity twice, even with a new member account.
The first request must include all existing public IDs in their original order.
Old records stay public. Later requests must supply the full updated list
privately. Keep an access-controlled backup in order. Losing it can block
future registrations. The fingerprint cannot reconstruct the list.

The public record still shows the SACCO, administrator, timing and a stable
binding to one roster. Observers may count registrations. The first request
also includes a fingerprint of the old public list in its public effects.
The new identity and member account belong inside the private request.
Never pass the Borsh-encoded `EnrollmentV1` in `private_v1` through a public
sender. A different client could publish it before the ledger rejects it.

## What the register checks

The [register](../../../programs/sacco_ledger/core/src/transition/register.rs)
keeps a digest of the ordered private history and a counter for each category.
For deposits, an identical retry lookup returns the previous receipt. A changed request using the same
ID fails. A different request for the same provider, destination and reference
fails even if the amount, clerk or deposit category changes.

For deposit lookups the register trims whitespace and normalizes provider case.
Stored identifiers must be canonical, with uppercase provider codes.
Destination and reference remain case-sensitive. Confirm provider rules and bind
the destination to an approved account before relying on this identity. A clerk
who invents a reference can still create a false attestation. Reconcile against
provider statements.

Each private entry must fit the one-shard budget. The prototype reads all earlier
entries and has linear verification cost. It needs durable private history and
bounded proof work before use at scale. A digest cannot recover missing records.

## One register per SACCO

The [deposit planner](../../../programs/sacco_ledger/src/plan.rs#L167) requires
six distinct accounts and the trailing `private_v1` argument. Legacy requests
lack this argument and fail decoding. The instruction index stays the same.
Before the first repayment the argument can contain a Borsh-encoded
[DepositContextV1](../../../programs/sacco_ledger/core/src/transition/register.rs#L206).
After that it must include the repayment history as described below.
It belongs inside the private proving request. Never log or send it publicly.

The first event that enrolls the private register can be a deposit or loan
disbursement. The verified, active SACCO's administrator must record that
event and must also be an approver. The program derives one public address
from the program and SACCO IDs. The public
record at that address holds a fingerprint of the SACCO and register IDs.
It contains no payment amount or reference. All later payments must use this register. An empty or changed register cannot silently replace the original.
There is no reset or key-recovery operation in this slice.

A public observer can still see the recorder, the SACCO and its binding address,
whether this is enrollment, and transaction timing. The fingerprint is stable.
Private account addresses are recomputed from the supplied public key material.
Each requires authorization. These checks do not prevent another client from
publishing sensitive instruction bytes before validation.

Each accepted deposit credits its member and stores a private Entry as the
receipt and pending item. Only the private category counter advances. The
public SACCO totals await a later grouped posting. A retry lookup on the
current authenticated history can recover the original receipt. Resubmitting
the transaction is rejected so it cannot credit the member twice.

## Confirming a deposit

The member checks the private receipt before approving it. A confirmation
means that the member acknowledges this payment. It gives no extra credit
and does not publish a total or show that the payment was included in a group.

Use the [confirmation payload](../../../programs/sacco_ledger/core/src/transition/deposit.rs)
only inside a private proving request. A trusted client must display the same
receipt it uses for `Entry::confirmation_digest()`. Include that digest, the
SACCO ID and the private descriptors in receipt, member, registered identity
order. All three roles need authorization. If the member is its own registered
identity, repeat the descriptor and submit two distinct wallet mentions.
The isolated wallet prototype resolves every mention privately. It cannot
verify that a person reviewed the right receipt.

Only the flag on the receipt changes. The register still commits to the
original acceptance. Always use `entry.acceptance()` when rebuilding register
history from a saved receipt. Never use the projected copy to show whether
a member confirmed. The register deliberately rejects changed history.
A second confirmation fails even if the caller refreshes the digest.

Older public receipts cannot use this private instruction. A registration
that used a public-only identity cannot supply the private identity witness.
Both cases need a migration or recovery policy before rollout. No public
fallback is available. A private transaction can still reveal timing and
the number of encrypted actions. Do not publish identifiers, wallet
descriptors, receipt digests or the private instruction bytes.

## Applying for a loan

The member asks to borrow a specific amount for a stated purpose. The new
loan starts in the applied state. The member record gains a loan ID. No
money moves and neither savings nor public lending totals change.

The wallet prototype takes the public SACCO first, then the private member,
new private loan and private applicant identity. The SACCO needs no signature.
All private accounts authorize. If the member is the registered signing
identity, supply its descriptor twice in the payload and mention it only
once in the account list. A public-only identity cannot use this path.

Encode [ApplicationV1](../../../programs/sacco_ledger/core/src/transition/loan.rs)
with Borsh inside the private proving request. Keep the payload off public
senders and out of logs. It carries the three private account descriptors,
amount, purpose, required approvals and planned evidence identifier length
in bytes. The only public application effect checks the approval count against
the active, verified SACCO. Observers can still see the SACCO, the threshold
and transaction timing. The committee needs a separate private read path.

The standard single-shard budget is 359 bytes. With the current member layout
eight loan IDs fit. A ninth fails even if older loans are closed because IDs
remain on the member record. Longer histories will need separate records.
Each application must also leave space for all required votes and the declared
evidence identifier. For example, two votes and a 46-byte identifier allow
102 UTF-8 bytes of purpose. This example does not set a fixed identifier size.
The estimate is supplied by the caller. Disbursement checks the
actual size. Accounts with extra shards need a wallet-level size check.

A repeat using the same loan account fails. Two applications with different
loan accounts are distinct requests even if they have the same amount and
purpose. A retrying client must reuse the original account. Keep all loan
instructions inside the private proving path.

## Approving or rejecting a loan

Suppose a loan needs two approvals. After the first approval it is still
pending. A different eligible committee account can approve it or reject
it. One rejection ends a pending application, even if someone else already
approved it. The first vote stays on the private record. No further votes
are accepted after a final decision. Neither decision moves money or changes
the public totals.

The ledger keeps the approval count required when the member applied.
It checks current committee membership at the active, verified SACCO for
every vote. The wallet experiment uses three accounts in order. The public
SACCO is read-only, the private loan authorizes its update, and a public
committee account signs. Both decisions produce the same public check for
the same signer. Observers can see the SACCO, signer and timing. They may
still draw conclusions from timing or later activity. The private loan
holds the applicant, amount, purpose, votes and decision.

The private request carries a Borsh-encoded `VoteV1`. Use
`Loan::approval_digest` for approval and `Loan::rejection_digest` for
rejection. Each digest is a fingerprint of the choice, the exact loan
record shown to the voter, the loan account ID and the voting account ID.
If another vote changes that record, read the latest loan privately and
ask the voter to review it again. Never refresh and resubmit silently.

The ledger rejects a vote from the applicant or member account and counts
each authorized committee account once. It cannot tell whether one person
controls several unrelated accounts. Before rollout, the SACCO needs a way
to verify who controls each committee account and handle conflicts of interest.
The private read path and wallet authorization arrangements are still pending.
The test supplies synthetic keys. It does not model distributing keys to
committee members.

## Recording a loan payment

Suppose a bank has already paid a member 200,000 shillings. An authorized
committee account records the payment. Logos checks the approved loan,
its link to the member, the agreed principal and the space for the actual
evidence identifier. It records the evidence identifier on the private loan,
changes its status to disbursed and saves a numbered private receipt in
one operation. A failure leaves all of those records unchanged. No money
moves through Logos. The debt is the disbursed principal less repayments on
the linked loan. Savings and share balances stay unchanged.

The wallet experiment expects seven distinct accounts in order. They are
the public SACCO, private member, private loan, public committee signer,
new private receipt, shared private register and public register binding.
The public checks expose the kind of activity, SACCO, signer, binding and
enrollment flag. Timing may identify a payment. Keep the entire Borsh
`DisbursementV1` request inside the private proving path.

Save the request ID and receipt account before submitting. After an uncertain
result, find the finalized receipt and compare it with the original request
and loan evidence before retrying. The ledger refuses a second recording.
It checks request IDs and provider, destination and transaction reference
against earlier disbursements in this SACCO. Use uppercase provider codes
and visible ASCII with no spaces. Destination and reference are case-sensitive.
Equal amounts with distinct transfers and loans are allowed.

Disbursements have their own consecutive numbers in the same register as
deposits. Every new payment checks the complete ordered disbursement history
against its saved fingerprint. Keep all receipts available privately. This
check grows with the history. The program also accepts the earlier 80-byte
deposit register on update and preserves its deposit history.

Public totals stay unchanged until a separate grouped reporting step.
These receipts are pending. Compare them in both directions with independent
bank or mobile-money statements. A missing real-world payment, a fabricated
reference or an incorrect evidence identifier requires external review.
The ledger checks that the identifier contains text. It does not fetch the
evidence or confirm settlement.

## Recording a repayment

Suppose a member owes 200,000 shillings and pays 50,000 by mobile money.
An authorized committee account records the payment after it happens.
The member still owes 150,000. A second payment of 150,000 closes the
loan. Each accepted payment creates its own numbered private receipt.
A failed payment leaves the debt, receipt numbers and register unchanged.
Savings and shares stay the same. Logos records payments made elsewhere.

The wallet uses the same seven roles as disbursement. The public binding
must already exist. A repayment cannot enroll a replacement register.
Public observers see the SACCO, the recording account, the register
binding, the activity type and timing. The loan, member, receipt,
payment amount, reference and outstanding balance stay private in the
tested flow. Public totals await grouped publication.

Save the request ID and receipt account before sending. After a lost
response, compare the finalized private receipt with the original request.
A second submission fails. Two payments of the same amount can both
count when their transfer details are distinct. Reusing the provider,
destination and reference is blocked even on another loan or a savings
deposit. Use the provider's uppercase code and visible ASCII without
spaces. Check destination and reference case against the statement.
Refer ambiguous or split payments for manual review.

The private `RepaymentV1` request includes the ordered repayment history
and the original deposit acceptances. Use `Entry::acceptance()` on
confirmed deposits. A later deposit uses `DepositWithRepayments`,
which wraps its usual `DepositContextV1` and the complete repayment
history. The old deposit request omits that history and therefore fails
after the first repayment. The register checks both histories to catch
missing, modified or repeated records. It accepts the old 80-byte and
120-byte register formats on update. The longer the histories grow,
the more private data the wallet needs to supply. Keep records private
and reconcile them against independent statements before publication.

## Development logging warning

The pinned LEZ dependency prints ciphertext and shared secret bytes on some
account decoding failures (lee/state_machine/core/src/encryption/mod.rs,
lines 203-214). The guest test uses only synthetic keys and selects a unique
fixture view tag before decoding. A tag is only one byte and can collide.
Remove or redact the dependency diagnostic and test failure paths before
using real keys. Keep diagnostic logs private.

## Verification and remaining work

The [native routing tests](../../../programs/sacco_ledger/tests/private_routing.rs)
exercise the LOGOS execution engine. The
[development proof test](../../../programs/sacco_ledger/client/tests/private_deposit.rs)
executes the compiled guest and checks public effects at each step.
It decrypts the new member and roster, uses that member as input to a deposit,
then decrypts the updated member, receipt and register. It uses that same
member and receipt for private confirmation and checks for zero public
account actions and an unchanged member balance. It then submits a private loan
application with the resulting member and identity. It checks the public
threshold effect and decrypts the loan and updated member. Two different
signers then approve that loan in sequence. A separate simulation starts
from the first approval and checks a second signer rejecting the application.
The test checks public actions and decrypts each updated loan.
It then uses the
approved loan, linked member and original deposit register to record a
disbursement and decrypt its receipt. It records two repayments, checks
the private receipts and verifies the final loan status and earlier records.
Run the test from
`programs/` after building the guest.
Set `SACCO_GUEST_ELF` to the generated `sacco_ledger.bin` and configure a compatible
RISC Zero server.

```bash
RISC0_DEV_MODE=1 cargo test --locked -p sacco_ledger_local_client --test private_deposit -- --ignored
```

Development mode produces fake proofs. Both tests use synthetic accounts and
do not validate live signatures, chain membership or settlement. Only the
ledger harness tests rollback of a rejected public effect.

Keep registration, deposits, confirmation, loan applications, votes, disbursements
and repayments disabled until
the integration authenticates the program, supplies private witnesses and
retrieves finalized private history. Member provisioning, recovery of
public-only identities, migration of old records, register recovery and public group reconciliation require separate work.
