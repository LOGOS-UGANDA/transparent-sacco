# Private wallet and supervisor access

Phase 4G-A · Issue #6 · Proposed design for a local pilot with fictional records

## Explain it to the team

Five members each save UGX 100,000. Each member should see their own receipt. Two different officers check the group. If it is safe to publish, the public savings total goes up by UGX 500,000. A sixth payment made after the officers fixed the group waits for the next review. The earlier public total can be correct even when it is behind.

A supervisor checking one of those receipts signs a request to see it. The wallet checks whether that person still serves on the Supervisory Committee. It can show the amount, deposit category and confirmation status. That permission ends after one check. It gives the supervisor no power to confirm a payment or approve a loan.

This is the intended demonstration. The app still blocks private writes. LOGOS records what happened elsewhere. It does not move members' money. If a payment never reaches the register, someone must compare the register with the provider's statement to catch it.

## What exists today

- The [roadmap](../../../docs/roadmap-sacco-pivot.md#L102-L111) calls for private balances and loans, auditor access and public totals. The [app guards](../src/sacco_core_impl.cpp#L209-L247) remain in place. [Audit history](../src/sacco_core_impl.cpp#L411-L421) returns period summaries.
- The [selected dependencies](../flake.nix#L5-L7) expose wallet-owned reads and a generic private sender. The sender resolves every account as private. The indexer exposes account, transaction and block lookups. No delegated viewing-key read was found. See the [wallet header](https://github.com/logos-blockchain/logos-execution-zone-module/blob/0f4aa1b847c9438fbe257d9ffe5bfe57affea009/src/lez_core_module.h#L49-L109), [sender loop](https://github.com/logos-blockchain/logos-execution-zone-module/blob/0f4aa1b847c9438fbe257d9ffe5bfe57affea009/src/lez_core_module.cpp#L1051-L1068) and [indexer header](https://github.com/logos-blockchain/lez-indexer-module/blob/87463b1173fc685dd40f789d5de013c2564519da/src/lez_indexer_module_impl.h#L54-L85).
- The [experimental helpers](lez-core.patch#L6-L18) are separate from the app. Their [caller-supplied program and instruction](README.md#L33-L38) are unsuitable for a trusted app entry point.
- The local [ledger plan](../../../programs/sacco_ledger/src/reporting.rs#L12-L69) and [supervisor reader](../../../programs/sacco_ledger/client/src/auditor.rs#L53-L154) define the checks to preserve.

## Proposed boundary

The following operations describe required behaviour. They are proposals, with no new SDK names or assumed endpoints. Keep the app disconnected until the wallet can demonstrate each required capability.

The app asks for a specific action through SACCO core. Core authenticates the session. A trusted wallet component independently checks permissions, loads the approved ledger program, builds the instruction and chooses the accounts. Keep its private storage and general signing functions inaccessible to the app and supervisor. Reject unsupported versions, unknown fields, caller-supplied program binaries, arbitrary instructions and account lists. Never retry using the public sender.

For registration, deposit, confirmation, loan application, approval, rejection, payout and repayment, accept only the fields for that action in a private session. Bind member access to the authenticated member. Verify committee authority against current SACCO state for each action. Reuse the corresponding ledger checks. Enable each action separately only after a private end-to-end test. Group reporting and supervisor access have separate permissions.

### 1. Submit a grouped report

Follow the [existing reporting rules](../../../programs/sacco_ledger/grouped-public-totals.md#L9-L28) and [pilot thresholds](../../../programs/sacco_ledger/grouped-public-totals.md#L47-L53).

| Request from an authenticated officer | Wallet work | Private response |
| --- | --- | --- |
| Prepare a review for a SACCO and month | Load the authorized register, complete ordered history, reporting positions, committee and opening totals at a verified finalized point. Reconcile provider entries. Store the review and fresh salt privately. | A session-bound review reference and the permitted review details |
| Freeze that review | Require separate preparer and reviewer approvals for this exact review and operation. Build PublishGroupedTotals with settle = false. | Pending until the private cutoff is final. Public totals stay unchanged. |
| Settle a frozen review | Refresh history including later payments. Check the frozen cutoff, current state and both approvals for settlement. Build PublishGroupedTotals with settle = true. | Pending until final, then the published totals and any private holds |
| Check progress using the operation reference | Verify the caller again and compare finalized reporting positions, report slots and SACCO totals with the stored intent. | Pending, frozen, settled, needs fresh review or unavailable |

Use the ledger's private_v1 encoding inside the wallet. Bind both approvals to the same program, SACCO, operation, month, review fingerprint and opening state. Require distinct authorized people with independent signing control. Never copy both signing secrets into the app. A freeze approval cannot authorize settlement.

| Position in the ledger call | Account | Visibility | Authorization required |
| --- | --- | --- | --- |
| 1 | Authorized register | Private | Yes |
| 2 | Address linking this SACCO to the register | Public | No |
| 3 | SACCO | Public | No |
| 4–7 | Next report addresses for savings, shares, principal issued and principal repaid, in order | Public | No |
| 8–9 | Preparer and reviewer | Public | Both |

Derive addresses from verified state. Reject repeated or swapped accounts. Supply all nine even if a category is held. Publish only eligible increases. Require five distinct members per category and no member above 40% after combining their payments. Hold groups that could reveal a person by subtraction. Assess savings and shares separately. Release loan payouts and repayments together or hold both. Leave expenses unchanged. A quiet month adds nothing. Never discard held receipts.

**Recovery.** Save the intent and its stable private operation reference before submission. Serialize reporting per register. Repeating the same intent returns its status. Reject reuse for a different intent. After a timeout or restart, check finalized effects before another submission. If finality or the outcome is uncertain, remain pending and block conflicting submissions. Never recreate a missing review from guessed data. If the committee or opening totals changed, replace the review against current state with fresh approvals. Preserve release positions. Follow the [closed-month rule](../../../programs/sacco_ledger/grouped-public-totals.md#L20-L28). Stop at the pilot history limit of 128 combined entries. Never trim history to fit.

### 2. Check one private record

Use the [existing challenge and role checks](../../../programs/sacco_ledger/client/src/auditor.rs#L84-L154). A challenge is a one-time request to prove who is asking. A commitment is a fingerprint used to check that a record matches the ledger.

1. **Select.** An authenticated supervisor presents an opaque reference for a previously authorized record. The wallet checks the private grant against the session, supervisor, SACCO, member, account and record kind. No search by arbitrary account ID. The supervisor cannot supply the committee, record contents or latest version.
2. **Find the current version.** Obtain the live SACCO and verified latest private action at a consistent finalized point. Require a trusted synchronized wallet history with a persistent finalized checkpoint, independent of the candidate records. A block height alone cannot prove which private record is current. If history has gaps, rolls back or lacks a verified current action, refuse the read.
3. **Ask for proof.** Create a fresh unpredictable 32-byte nonce inside the wallet. Keep the selection and challenge private. Give the supervisor's trusted signer the read-only purpose, approved display context, one-time reference and existing read challenge message. The signer must verify the context against the signed request and use its own identity. If it cannot verify the binding, stop. Never offer arbitrary signing.
4. **Complete once.** Accept only the reference, identity and signature in the same authenticated session. Atomically consume the challenge before verification. Expire it on timeout, logout, restart, grant change or record change. Refresh the committee and latest version before release. Reject inactive or unverified SACCOs, removed supervisors and conflicting administrator, treasury or approver roles. Reject any change during the check.
5. **Show only the permitted fields.** Require exactly one matching verified action and a matching opened account. Pass the verified inputs to the existing reader. On failure show “Record unavailable” without revealing whether another person's record exists. Clear results when the view closes or the session ends.

The [reader's allowed results](../../../programs/sacco_ledger/client/src/auditor.rs#L12-L44) are the complete response allowlist. For app transport, represent amounts as exact unsigned decimal strings in the ledger's units. Do not round through floating point.

| Record | Supervisor may see |
| --- | --- |
| Member | Savings and shares |
| Deposit | Category, amount and confirmation |
| Loan | Principal, principal repaid and status |
| Disbursement | Principal paid out |
| Repayment | Amount paid back |

Never send the auditor a wallet handle, private keys, full account, payment reference, loan purpose or transaction submission capability. Keep secret inputs, review data, identifiers, signatures and read results out of public calls, logs, analytics, crash reports and persistent UI caches. Limit diagnostics to a coarse outcome and a short-lived unrelated support reference.

**Limit of this design.** The wallet decides which records it can present. A supervisor cannot independently discover a withheld record. Revocation blocks future reads but cannot erase what somebody already saw. If independent access is required, this design alone cannot meet it. See [the existing reader's limits](../../../programs/sacco_ledger/client/auditor.md#L26-L30).

## What must be demonstrated before enabling the app

Use synthetic data. These are proposed checks, with no results claimed.

| Try this | Required result |
| --- | --- |
| Freeze five equal deposits, add a sixth, then settle twice after a simulated lost reply | One increase of UGX 500,000. The sixth receipt remains pending. |
| Remove or duplicate a registered receipt, use one signer twice, change the program or swap report slots | Reject the submission. No partial public or private update. |
| Try four members, exactly 40%, then above 40% | Hold four members. Exactly 40% can qualify if all other checks pass. Hold above 40%. |
| Only loan payouts qualify, then both loan groups qualify | Hold both first. Later release both once. |
| Interrupt before finality, restart with stale wallet data or lose the frozen review | No blind resend, stale result or invented opening balance. |
| Read a repaid loan with an older outstanding version still present | Show the verified repaid version. Withhold the result if the latest version is missing or duplicated. |
| Replay a signed read concurrently, change member, revoke access mid-read or attempt a write | At most one approved read. Refuse changed, revoked and write requests. |
| Inspect public traffic, logs and UI storage after success and failure | No private payloads, individual amounts, identifying references or keys. Check public metadata for inference risks too. |

The first implementation decision is whether the wallet can build the exact nine-account transaction and collect two independent authorizations. Separately demonstrate trusted latest-record discovery, identity signing and permission changes before connecting supervisor reads. Until those checks succeed, leave the corresponding app controls disabled.
