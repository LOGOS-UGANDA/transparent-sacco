# Phase 4 privacy decisions

**Draft for [Issue #6](https://github.com/LOGOS-UGANDA/transparent-sacco/issues/6#issuecomment-6549122229). The contributor selected Option B for amount visibility. Implementation and operating rules await review.** Group custody was agreed separately. The letters in Q5 refer only to amount visibility.

## What the team needs to decide

If a public savings total rises from UGX 500,000 to UGX 510,000 after just one deposit, anyone can work out the UGX 10,000 amount. Knowing who was at the counter may identify the member. Encrypting the receipt alone cannot prevent this.

**Decision for Q5 — Option B.** Keep individual amounts private and publish grouped totals. Public totals will lag behind private entries. Keep expenses public. We record payments made elsewhere. The ledger never moves funds.

**Evidence key.** Paths are relative to this repository except for the prefixes below. The pinned LEZ revision is [1a003bfb](https://github.com/logos-blockchain/logos-execution-zone/tree/1a003bfbfb89fcf987f62975cd08a401169e1b8c) (`scaffold.toml:4–6`, `programs/Cargo.toml:18–23`). Scope comes from `docs/roadmap-sacco-pivot.md:102–112` and `S/core/src/lib.rs:1–6`.

| Prefix | Source directory |
| --- | --- |
| S | This repository, `programs/sacco_ledger` |
| C | LEZ, `lee/state_machine/core/src` |
| L | LEZ, `lee/state_machine/src` |
| P | LEZ, `lee/state_machine/src/privacy_preserving_transaction` |
| W | LEZ, `lez/wallet/src` |
| K | LEZ, `lee/key_protocol/src/key_management` |

## Q1. What can a reader of the chain see?

**Today the app sends a public transaction.** Its message contains the instruction bytes. A reader who knows the format can decode amounts, references and other supplied fields. See `modules/sacco_core/src/sacco_core_impl.cpp:543–548`, `L/public_transaction/message.rs:12–20`, `S/core/src/lib.rs:335–340,358–363,388–405`.

**With a privacy-preserving transaction**, the instruction goes into the prover's initial request. The published transaction contains a message, signatures, public keys and proof. The message has no separate raw instruction field. It does carry public account IDs and effects, nonces, validity windows, program claims and private actions. Private actions contain a nullifier (a marker used to prevent reuse), a root, a commitment and an encrypted result. This describes the wire format. It does not establish secrecy from the operator preparing the proof, client logs or observers combining other clues.

- Input path — `P/circuit/mod.rs:182–191,267–295,334–355`, `C/execution_state.rs:19–24`, `C/circuit_io.rs:103–119`.
- Published data — `P/transaction.rs:9–13`, `P/witness_set.rs:8–12`, `P/message.rs:16–32,65–84`, `C/circuit_io.rs:228–258`.
- Effects are encoded as readable Borsh bytes, then copied to public actions. See `C/program/mod.rs:99–111,735–751`, `C/execution_state.rs:62–66,443–460`.

### What if we change only the transaction route and account types?

Assume Sacco remains public and Member, Deposit and Loan become private. These are predictions from the current planner, pending a mixed SACCO test.

| Instruction | Information in the public Sacco effect | Information sent to private shards | Source |
| --- | --- | --- | --- |
| RecordDeposit | Recorder, exact amount and deposit type | Balance change and deposit including reference | `S/src/plan.rs:111–156` |
| ApplyLoan | Required approval count | Principal and purpose in Loan, loan ID in Member | `S/src/plan.rs:180–213` |
| ApproveLoan or RejectLoan | Approver ID | Vote on the loan | `S/src/plan.rs:214–245` |
| DisburseLoan | Approver and exact principal | Loan evidence identifier and principal | `S/src/plan.rs:246–271` |
| RecordRepayment | Approver and exact amount | Repayment amount and reference supplied to the loan transition | `S/src/plan.rs:272–298` |

The application amount can stay out of the public effect yet later appear at disbursement. The public membership list also stores identity IDs (`S/src/plan.rs:94–109`, `S/core/src/transition/sacco.rs:97–109`). A public signer or a known identity may help link activity. The source above does not prove that outsiders can identify a particular private member in every transaction. Review the notice's timing and amount claims together (local draft for [PR #22](https://github.com/LOGOS-UGANDA/transparent-sacco/pull/22), `docs/privacy-for-members.md:47–54` on `issue-6-privacy-explainer`).

## Q2. Can one transaction change both types of record?

**Yes at the LEZ level.** The upstream mixed-account test checks one public effect and one private action and decrypts the result (`P/circuit/tests.rs:59–117`). That is an upstream example, not a test run of this SACCO flow.

1. The wallet supplies account selectors and private witnesses (the extra private data needed for the proof). Accounts with matching witnesses are treated as private. Missing witnesses can route an account down the public path. Require an explicit privacy check before sending. Never silently retry as public. See `W/lib.rs:723–753`, `C/execution_state.rs:228–253`.
2. **Plan** names each change using account IDs, authorization flags, program IDs and the instruction. The ordinary account metadata has no privacy flag. **Apply** receives one shard's previous bytes and its effect. It cannot look up another member's balance to check a total. See `C/program/mod.rs:59–63,114–120`, `C/execution_state.rs:283–324,377–399`, `S/src/apply.rs:6–18`.
3. Private effects run during proving. Public effects wait for settlement. The circuit emits an encrypted result covering each private account's shards. The validator checks the proof, commitments and nullifiers and applies public effects to current public state before returning the combined change. See `P/circuit/mod.rs:199–203`, `C/execution_state.rs:443–460,499–545`, LEZ `lee/privacy_preserving_circuit/src/output.rs:33–100`, `L/validated_state_diff/mod.rs:387–424,556–590`.
4. A deposit currently sends the same amount to three effects. The public transition checks the recorder and increments a running count. A period summary compares against those stored counters. Neither operation recomputes the sum of private balances. See `S/src/plan.rs:125–155`, `S/core/src/transition/sacco.rs:111–138,154–175,205–228`.

**Acceptance test to require later.** Exercise a real SACCO deposit with public Sacco and private Member and Deposit. Inspect decoded public effects, check both decrypted results, and try an unauthorized recorder and a missing witness. Verify rejection leaves no partial update. Task 1B covered only a custom record in development mode.

## Q3. How large are the private records?

**359 bytes of record data fit in a 512-byte ciphertext with one nonempty shard.** Larger notes still work at the encryption layer, but their length becomes visible. The wallet comment mentions 363 bytes and an 81-byte header. The implementation uses a 97-byte header. Use the measured layout.

| One private account | Bytes |
| --- | ---: |
| Fixed kind header | 97 |
| Nonce | 16 |
| Number of shards | 4 |
| One program ID and one byte-vector length | 32 + 4 |
| Total overhead | 153 |
| Available within the standard pad | 512 − 153 = 359 |

Every additional nonempty shard uses 36 bytes plus its data. These numbers exclude other transaction fields. The wallet warns using the previous account state, so check the proposed new state too. The circuit permits a requested padding floor up to 8,192 bytes. Raising it for a single sender can make that sender stand out and adds traffic. The wallet also pads the number of private inputs to seven where possible. Above seven it warns and the count is exposed.

Evidence — `W/account_manager.rs:26–32,305,451–474,956–960`, `W/lib.rs:734–749`, `C/program/mod.rs:203–215`, `C/account.rs:81–90,102–109,137–159,238–245`, `C/account/data.rs:7–10,34–39`, `C/encoding.rs:16–29`, `C/encryption/mod.rs:17–21,123–158`. The separate shard conversion limit is 100 KiB. That limit says nothing about hiding the length.

### Borsh sizes

Count UTF-8 bytes, including multi-byte characters. Let n count loan IDs, r reference bytes, p purpose bytes, v approvals plus rejections and c evidence identifier bytes.

| Record | Encoded record bytes | Consequence under the one-shard assumption |
| --- | --- | --- |
| Member | 100 + 32n | Eight IDs leave 3 bytes. Nine exceed the pad by 29. At 128 IDs the record is 4,196 bytes and the note is 4,349 bytes. |
| Deposit | 118 + r | 241 reference bytes exactly fit. At 242 the note reaches 513 bytes. |
| Loan | 143 + p + 32v, plus 4 + c when evidence exists | The variable fields share 216 bytes. With p = 20, v = 2 and c = 46, the record is 277 bytes and the note is 430 before padding. With p = 20 and six votes, adding even one evidence byte takes the note to 513. |

The member base includes two IDs, two 16-byte amounts and a vector length. Deposit includes three IDs, one amount, classification, string length and confirmation flag. Loan includes three IDs, two amounts, purpose length, status, two vector lengths, evidence option tag and threshold. The transitions require nonempty text but give no fixed business maximum for these strings in the inspected checks. A rejection ends voting. The configured threshold is at most one below the approver count. Do not add two full 32-entry vote lists as a reachable worst case.

Evidence — `S/core/src/lib.rs:20–26,46–68,151–193`, `S/core/src/codec.rs:8–12`, `S/core/src/transition/member.rs:58–67`, `S/core/src/transition/deposit.rs:9–18`, `S/core/src/transition/loan.rs:21–26,40–96,111–125`, `S/core/src/transition/sacco.rs:44–74`.

**Measurement method.** An external scratch check serialized the extracted record definitions with Borsh and wrapped each result in a real LEZ Account with one shard. It compared the record and note lengths with these formulas in 13 cases. It used synthetic values to check layout, including a 32-vote stress case. It did not validate business rules or produce proofs. To reproduce, encode the record, insert it into an empty account with one program ID, and add `PrivateAccountKind::HEADER_LEN` to the length of `account.to_bytes()`.

**Recommendation for review.** Keep the member record small and store longer loan histories in separate bounded private records. Set byte limits for text and plan for a loan's final votes and evidence before accepting it. Check new records against the size budget. Splitting records adds lookups and can reveal activity counts. Accepting variable lengths instead is simpler but can expose growth patterns. Neither approach is selected.

## Q4. Can the Supervisory Committee read without writing?

**A viewing secret can open a matching note. A complete view-only wallet sync path was not found.** A reader must know which account and note to inspect, obtain the encrypted result and its associated public data, and have the correct viewing secret. A viewing public key alone is insufficient.

- The viewing secret has two halves, `d` and `z`. The wallet uses them with the note's ephemeral public key to recover a shared secret. Decryption uses that secret, the ciphertext and the action's nullifier. See `K/secret_holders.rs:22–43`, `W/lib.rs:1060–1076,1117–1127`, `C/encryption/mod.rs:187–215`.
- Updating an existing private account needs a nullifier secret. A regular account's authorization secret is checked against that secret when provided. The viewing secret alone supplies neither. See `K/secret_holders.rs:89–118`, `C/execution_state.rs:208–222,334–349`, LEZ `lee/privacy_preserving_circuit/src/output.rs:59–73`.
- A custodian with the Group Master Secret and account identifier can derive the full key holder. This does not enforce a two-person rule. The loan approval threshold is a separate program check. Never give the auditor the group secret, full key holder, authorization secret or nullifier secret. See `K/group_key_holder.rs:125–164`, `K/secret_holders.rs:37–43`, `W/lib.rs:493–516`, `S/core/src/transition/loan.rs:40–68`.
- The shared wallet sync path derives full keys and tracks future updates with the nullifier secret. Its local account reader returns stored state. The imported private account path takes a key chain. No dedicated viewing-secret-only import and sync entry point was found in the inspected wallet. See `W/account_manager.rs:34–70`, `W/storage/key_chain.rs:342–357,421–451,489–501`, `W/lib.rs:595–607,1040–1082`.

**Recommendation for review.** Test a separate reader with only per-account viewing secrets and authenticated public account descriptors. Verify that it finds the correct latest state after successive updates, handles unrelated notes, rejects writes and keeps secrets and decrypted data out of logs. The current shared sync logs the new account and one decryption error path prints sensitive data (`W/lib.rs:1074–1079`, `C/encryption/mod.rs:203–214`). Do not promise complete audits until discovery, freshness, key distribution and revocation have been tested. A former reader could retain keys and copies. The module APIs still require their own verification.

## Q5. What should happen to individual amounts?

| Option | What an observer learns | Public totals and cost |
| --- | --- | --- |
| A. Keep amount-bearing instructions public | Instruction fields can include amounts, member IDs, references, purposes and evidence identifiers. A public-only submission cannot deliver the proposed private updates. Separate submissions would need reconciliation. | Immediate public counts are simple. Coordinating separate private writes adds failure modes. Weakest privacy. |
| B. Keep individual amounts private and publish grouped changes | Private requests carry individual amounts. Public authorization checks can still expose officials and timing. Publish only combined amounts. Small groups and overlapping reports can reveal individuals. | Totals stay public but lag. Highest complexity. Requires a new way to post aggregates, prevent repeats and omissions, and reconcile private entries. |
| C. Use mixed transactions with immediate public totals | The application principal, purpose and references can stay in private effects. The deposit amount, disbursed principal and repayment are readable in today's public effects. Public changes also reveal the difference. | Immediate totals and one transaction per operation. Less work than B, with a material privacy limitation. |

**Proposed implementation of the selected Option B.** Keep the numeric inputs to `RecordDeposit`, `ApplyLoan`, `DisburseLoan` and `RecordRepayment` inside the private proving request. Block the public client route for these operations. Retain the public approval checks, but remove individual amounts from the public effects. Preserve the private principal check. Introduce a separate authorized posting of category totals for non-overlapping groups with unique identifiers, duplicate protection and explicit reconciliation before closing a period. Keep public expense reporting unchanged. Existing period summaries merely compare existing counters, so this would require new program work. No built-in SACCO batching feature is assumed.

Evidence — Q1 instruction table, `S/core/src/transition/loan.rs:104–125`, `S/core/src/transition/sacco.rs:111–175,205–228`, `S/core/src/lib.rs:82–105,335–405`. Trusted tallies remain a policy choice under all three options. No proposed option proves that the public total equals every private balance added together.

## How to make grouped reporting reliable

**Proposed implementation contract for review.** These rules are design work. The current program still increments individual public counters (`S/core/src/transition/sacco.rs:111–138,154–175`). Start with savings deposits. Carry the same controls over to share capital, principal disbursed and repayments. An application, approval or confirmation must never add the amount again.

### From a receipt to a public figure

1. **Give the entry one permanent identity.** Save an opaque request ID before sending. Retry with the same ID after a timeout, restart or reconnect. Store the canonical request privately. Return the original outcome for the same request. Reject a changed amount or member with the same ID. Also enforce a separate private uniqueness check on the SACCO, payment provider, destination account and stable source transaction ID. A second clerk can enter the same payment with a new request ID. Route ambiguous references or split receipts for manual matching. Equal amounts alone are never duplicates. Keep these checks in shared authoritative state across devices.
2. **Make recording and reporting inseparable.** In one accepted transaction write the member change, private receipt, duplicate guards and a private pending entry. If any part fails, none takes effect. Allocate the next consecutive number on acceptance within each SACCO and category. Reject competing writes against stale state. A failed attempt consumes no number. Keep the local pending queue for retries, but rebuild it from finalized records after a crash. This adapts the [AWS transactional outbox pattern](https://docs.aws.amazon.com/prescriptive-guidance/latest/cloud-design-patterns/transactional-outbox.html) and [TigerBeetle's durable client IDs](https://docs.tigerbeetle.com/coding/reliable-transaction-submission/). Compare reused IDs with the original inputs as in [Stripe's retry handling](https://docs.stripe.com/api/idempotent_requests).
3. **Freeze a complete group.** For each category, select every accepted entry after the previous reconciled number through a fixed cutoff. Entries arriving later wait for the next group. Use private, bounded pages for the list. Check consecutive numbers, unique source IDs, count and checked integer sum against the authoritative entries. A missing, repeated, substituted or out-of-order entry stops publication. Store the exact membership privately and bind approvals to that immutable version. Do not let an operator choose a convenient subset.
4. **Match to outside evidence.** A second authorized reviewer compares each accepted receipt to a bank or mobile-money statement and matches in both directions. Investigate unmatched lines, reversals, currency differences and disputed references. Keep the review evidence private. An entry that nobody recorded has no internal sequence number. Only independent evidence can expose that gap. Without it, mark the report unreconciled and block final close. This adapts [Stripe's itemized reconciliation](https://docs.stripe.com/reports/payout-reconciliation).
5. **Publish once.** Use an ordered report number scoped to the SACCO and category, separate from private receipt numbers. Require the next number and the expected previous report. Bind approval to the SACCO, category, report number, private group version and combined delta. In one mixed transaction advance the private cutoff and mark the group posted while updating the public counter and report number. The public effect carries the aggregate, never the private range, list, IDs or individual amounts. Check arithmetic overflow. For an uncertain reply, look up the finalized posting before retrying. An identical replay returns the existing result without adding again. Conflicting, stale, skipped or overlapping reports fail. Reconcile local state after finality before preparing another group.
6. **Close with evidence.** Privately verify that opening pending entries plus accepted entries equal published entries plus closing pending entries, by both identity and value. Check that the new public number equals the previous public total plus the approved aggregate. Record corrections as linked adjustments, protect them against replay and prevent underflow. Never quietly edit a published figure. Keep a period provisional if it has unreported activity. Existing period checks alone cannot detect omitted receipts (`S/core/src/transition/sacco.rs:205–228`).

### Privacy, delay and operational cost

- **Small groups.** Proposed pilot rule for discussion only — require at least five distinct members per released category. Five payments from one person count as one contributor. Check for one dominant contribution and whether previously released totals, subtotals or corrections reveal a suppressed amount by subtraction. Withhold complementary totals too when necessary. Five is a starting assumption, not a guarantee. The [ONS guidance on differencing](https://cy.ons.gov.uk/methodology/methodologytopicsandstatisticalconcepts/disclosurecontrol/policyonprotectingconfidentialityintablesofbirthanddeathstatistics) explains why separately safe tables can disclose a hidden value when combined.
- **Quiet periods.** Prepare groups at each reporting checkpoint. Carry an unsafe group forward intact and alert the committee privately. Show the last confirmed public total and its coverage, with a clear stale indicator. Never release a lone amount merely to meet a deadline. If even a pending indicator would expose rare activity, show the same scheduled status for all categories. A small SACCO may need a different publication policy. Agree the maximum tolerated lag, escalation owner and period-close treatment before launch.
- **Responsiveness.** Give members private confirmation as soon as their entry is final. Show the difference between a recorded receipt and inclusion in a public report. Keep expenses public. Never present a delayed figure as live. Keep the audit role read-only. A reviewer who authorizes publication must be a separate authorized operator.
- **Implementation cost.** Use one set of rules for every category and bounded private records. Avoid scanning all history for each deposit. A shared counter can cause write conflicts, so retry with the original ID after reading fresh state. Test the size and private account count of each operation against Q3. Do not assume the entire group fits in one proof.
- **Trust boundary.** The public shard cannot read private totals directly (Q2). The implementation plan must show how a report request is checked against the frozen private group in the same transaction, how the canonical accounts are bound to the SACCO, and how missing witnesses and alternate public routes are rejected. If that cannot be enforced, stop and report the gap. Keep the independent review and label totals as trusted tallies. No software can certify an outside payment that was never reported or independently matched.

### Acceptance examples for the implementation plan

| Case | Required result |
| --- | --- |
| Lost reply, restart, same request twice | One receipt, one balance change, one pending entry |
| Same reference from two devices with different IDs | One accepted entry or a held discrepancy |
| Different references with the same amount | Both retained after verification |
| Group expects 41 through 45 but receives 41, 42, 44, 45 | Block reporting and identify 43 privately |
| Entry 46 arrives after the cutoff | It stays pending for the next group |
| Two simultaneous publishers or a retry after lost confirmation | Exactly one increment, one report and one cutoff advance |
| Private group sum differs from public delta, or the public check fails | Reject the whole operation, with no partial advance |
| Unmatched statement line or missing statement | Escalate and keep final closure blocked |
| Five entries from one member, overlapping totals or an identifying correction | Hold publication and recheck disclosure risk |
| Key rotation with pending entries | Reconcile the old cutoff and pending IDs before enabling the new writer |

**Decisions still needed before implementation.** Confirm the minimum group and dominance rule, acceptable reporting delay and escalation, who checks independent evidence, and how to treat periods with carried entries. Approve the storage and auditor safeguards separately. Keep the notice unpublished.
