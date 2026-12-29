# Grouped public totals for Transparent SACCO

**Phase 4, issue #6 · Option B · Grouped reporting in the main ledger**

A member should be able to check a private receipt as soon as it is final. Everyone else should be able to see how much the SACCO received or paid out once a group is safe to publish. The public number may lag behind the private records. Logos records money movements made elsewhere.

The main ledger now supports grouped reporting in local tests. Live wallet submission stays disabled. The [roadmap](../../docs/roadmap-sacco-pivot.md#L102-L111) and [visibility table](../../docs/roadmap-sacco-pivot.md#L170-L182) define the scope.

## From private receipts to a public summary

Five members each save UGX 100,000. A preparer and a different reviewer agree on which payments to check. A sixth member saves UGX 100,000 while the first group is being reviewed. The SACCO has recorded UGX 600,000 privately. The first approved public increase is **UGX 500,000**. The sixth payment waits. When four more members join that pending group, the next approved increase is UGX 500,000. The public savings total reaches UGX 1,000,000. The first summary still says UGX 500,000.

The [main ledger test](tests/grouped_reporting.rs) records deposits through the normal instruction. The [compiled program test](client/tests/savings_approvals/capital.rs) starts with a register prepared using the four payment transitions. Both use fictional data.

1. **Record the payment.** Keep the receipt private. The register remembers each accepted payment in order.
2. **Freeze the review.** The two signers use `PublishGroupedTotals` with `settle = false`. The ledger checks the entire payment history against the authorized register. A missing or invented payment stops the update. The private register saves the cutoff and a fingerprint of the review. No public balance changes.
3. **Publish together.** Both signers use the same instruction with `settle = true`. The ledger checks the frozen review and current SACCO state. Savings and shares can qualify separately. Loan principal and repayments always qualify together. The approved reports, public balances and private bookmarks all succeed together or all remain unchanged. Expenses keep their existing value.
4. **Take a snapshot.** The existing `PostPeriodSummary` instruction copies the published totals. It cannot add missing payments. A snapshot describes what was public at that point. It does not certify that every private payment has cleared review.

If the opening totals or committee change, repeat the review against the latest state. A replacement freeze must identify the pending review using the current register. It invalidates the old approval and leaves all release positions unchanged. If a summary has already closed the pending month, use the first month after the latest summary and check the complete pending group again.

### Private client requirements

Use only the private LEZ transaction path. The [interface](idl/src/lib.rs) appends one instruction to the existing list. Its `private_v1` field contains a Borsh-encoded [request](core/src/transition/register/savings/grouped.rs). Never paste it into a public JSON call, a diagnostic log or a public report. The register is the private authorized account. The public accounts are its binding address, the SACCO, four derived report addresses, the preparer and the reviewer. Only those two public signers authorize the transaction. Unreleased report addresses receive no write.

Keep the frozen input, fresh random salt and review evidence private until settlement. The wallet must retain the approved book and supply complete histories including later payments. At settlement the original cutoff controls the amounts. For another review, read the current register and its [reporting position](core/src/transition/register/savings/grouped/ledger.rs). An initial freeze starts with zero release positions and requires matching opening totals. Existing nonzero public payment totals without reporting positions need separate reconciliation before adoption.

The local implementation accepts at most 128 combined historical deposits, payouts and repayments. Older register layouts are read on the ledger. Existing pilot files and deployed accounts have not been migrated. People must still reconcile provider statements, verify independent signers and check what outsiders could infer. The remaining sections explain the policy and earlier experiments, including the separate savings-only pilot.

## A report the team can explain

Suppose the last public savings total was UGX 8,000,000. The SACCO has already reported private receipts through number 40. Five members have since saved the following amounts. This table is a **fictional private review sheet**.

| Private receipt | Member | Savings in UGX |
|---|---|---:|
| 41 | A | 500,000 |
| 42 | B | 300,000 |
| 43 | C | 700,000 |
| 44 | D | 200,000 |
| 45 | E | 300,000 |
| **Combined** | | **2,000,000** |

The largest share is 35%. If all checks below pass, the public report can say **Savings increased by UGX 2,000,000. Total reported to date is UGX 10,000,000.** It also shows the reporting month and public report number. The table, receipt numbers and number of members stay private.

If receipt 43 is missing, the report stops. If receipt 46 arrives after the group is fixed, it waits for the next group. If a bank statement shows a sixth payment nobody entered, only a comparison with that statement can reveal the omission. A valid ledger history alone cannot certify a bank payment.

## Approved pilot rules

| Question | Approved pilot rule | Alternative and trade-off |
|---|---|---|
| How many contributors? | At least **5 distinct members per category**. Combine all of one member's entries first. | At least 10 offers more protection but small SACCOs may wait longer. |
| How large can one share be? | **At most 40%** of the category increase per member. Also hold any group that could reveal an individual by subtraction or known facts. | A 30% cap blocks more concentrated groups, including the example above. |
| When to report? | Review at each monthly reporting checkpoint. Carry an unsafe group intact and alert the committee privately. Escalate to the chair after **2 consecutive held checkpoints**. Never override the privacy checks. | Review more often for fresher totals, with more chances to infer individual payments from changes. |
| Who signs? | One authorized committee preparer and a different authorized committee reviewer. The reviewer independently checks statements and must not have recorded any included entry. The auditor remains read-only. | Require a third eligible committee signer for stronger oversight. With too few independent signers, publication waits. |
| What if one category is unsafe? | Allow independent safe categories after checking all related releases. Treat loan disbursements and repayments as a pair at one cutoff. Keep the affected period provisional. | Hold all four categories together. Simpler to explain, but one quiet category can delay every figure. |

These limits reduce risk but cannot guarantee anonymity. Count distinct member accounts in the ledger and have the reviewer check for linked accounts or duplicate identities. Five receipts from one person count once. A member with two receipts of UGX 450,000 each in a UGX 2,000,000 group contributes 45%, so the group waits even with four other members. Use whole UGX. For a positive total, compare the largest member sum with `floor(2 × total / 5)` using checked or wider arithmetic. Equality passes the numeric rule. No rounding up.

**Check the information people can combine.** Successive cumulative totals reveal the change between them. Apply the rules to that change. Never publish overlapping windows, a partial subtotal, a correction or a separate overall figure that lets someone reconstruct a held value. For example, a combined increase of UGX 2,100,000 and visible savings of UGX 2,000,000 disclose UGX 100,000 of otherwise hidden shares. Withhold the combined figure too. Check equal-value groups, known payments, other public reports and timing privately. A reviewer can hold a group even if the numeric tests pass. No signer can waive a failed test.

## Which money counts?

| Category | Include once, on final acceptance | Public counter |
|---|---|---|
| Savings | Savings deposit amount | `total_deposits_savings` |
| Share capital | Share deposit amount | `total_deposits_share_capital` |
| Disbursed loans | Principal actually recorded as paid out | `total_loans_disbursed` |
| Repayments | Amount received against a loan | `total_loans_repaid` |
| Expenses | Continue the existing public execution path | `total_expenses` |

Applications, votes, member confirmation and report retries contribute zero. A member confirmation changes the receipt's confirmation flag. Always use its original acceptance for the register. A disputed payment stops review of the affected group. Do not drop the disputed row to make the rest publishable.

The first four figures are cumulative flows. Do not present them as cash on hand. Show outstanding principal only from disbursements and repayments with the same verified coverage, after checking the opening loan balance and subtraction. If the two sides have different coverage, show the last aligned figure and its checkpoint. Never subtract a fresh repayment figure from an older disbursement figure.

## From receipt to publication

1. **Establish the opening position.** For each SACCO, reconcile existing public figures, private history and independent statements. Record the exact last included receipt number per category. A fresh empty ledger starts at zero. A legacy total must have evidence for its opening balance and the boundary between previously counted and pending entries. If the boundary is unknown, block activation. Never assume a nonzero total can safely be replayed from receipt one.
2. **Fix the checkpoint.** An authorized preparer freezes all current category counts and history fingerprints together in the single registered private book. Use the latest finalized state at the agreed checkpoint, not a user-picked end number. Save the opening cutoffs, category report numbers, policy version, checkpoint and evidence of the statement boundary privately. Use the same agreed boundary for the expense snapshot. Late entries go into the next review with their original payment dates retained privately. New receipts may continue into the live history. They cannot change what the reviewers are signing.
3. **Build the complete group.** For each category, start one after its last published receipt and include every receipt through its frozen count. Authenticate the ordered history against the saved fingerprints. For savings and shares, verify the combined deposit stream first, then separate the two categories and verify each sequence. Check ownership, unique payment identifiers, consecutive numbers and sums. Count each member once across the entire category, including across page boundaries. Reject missing, duplicated, reordered or altered entries. An empty interval produces no money report.
4. **Reconcile both ways.** The independent reviewer matches each receipt to one bank or mobile-money line and each relevant line to one receipt. Compare account, provider, reference, direction, amount, currency and checkpoint. Retain the private matching record. Separate genuine timing differences with evidence. Hold missing statements, reversals, split transfers, duplicate references and unexplained differences. Check that the same incoming transfer was not used for both savings and repayment. The auditor can inspect the evidence without a signing key.
5. **Approve the exact version.** Check the privacy rules and related public disclosures. A hold leaves all affected receipt numbers pending. At the next checkpoint include the entire backlog plus new entries. Any change to the group, policy, evidence or public increase requires new approval. No selective removal or silent resubmission.
6. **Publish once.** The authorized signers approve one transaction that advances the private boundary and updates the corresponding public totals together. Confirm finality before marking receipts included. After a lost response, find the finalized report by its public number and compare it with the approved version. If it matches, return the saved result. If it conflicts, stop for review. Never add the amount a second time.
7. **Balance the books.** For every category check both receipt identities and amounts. Opening pending plus newly accepted equals published plus closing pending. Public closing total equals public opening total plus the approved increase. Carry forward every unmatched or unsafe item. A correction needs a separately approved, uniquely identified adjustment linked privately to the original, with the same review and privacy tests. Until that process exists, hold the affected report and escalate. Never rewrite history or silently lower a counter.

## What members see when reporting waits

Show the last verified amount and its coverage at every scheduled checkpoint, including quiet ones. Use the same neutral message for a held group and no new activity. For example, **Last verified total UGX 8,000,000. No newer figure published.** Avoid displaying pending counts, hold reasons or zero activity as a substitute for missing data. Signer accounts, the SACCO, publication timing, category and changes may still be visible.

A public period summary is a snapshot of already published cumulative figures. Final close requires every category through that checkpoint to be covered and reconciled. While any category is outstanding, keep the month provisional and reserve its final label. A group that combines several months must not be split publicly to backfill a small month. Mark earlier months as covered by the later combined release, retaining exact monthly figures privately. If the cumulative public counters have advanced beyond the target checkpoint, never copy newer values into a historical label. Use the immutable checkpoint records or leave the historical label unissued. A public snapshot cannot certify that all payments were entered.

## What the savings pilot does today

The [private calculation](core/src/transition/register/savings.rs) takes a trusted snapshot of the register, the last reported savings receipt number and amount for this SACCO, and all deposits and repayments through that snapshot. It checks both histories and the previous savings sum, then combines each member account's new savings. Shares and repayments contribute nothing to savings. Only the original acceptance of a confirmed deposit counts.

| Private result | What the team should do |
|---|---|
| No new savings | Keep the last verified figure. |
| Hold | Retain every pending receipt. At the next checkpoint use the same opening position and the complete updated history. |
| Candidate | Review the proposed increase and closing total privately. Check statements, linked identities, other disclosures and independent approvals before any release. |
| Error | Stop and investigate the history, opening balance, capacity or arithmetic. Never shorten the group to force a result. |

### How the local checkpoint works

Suppose the SACCO has 100 accepted deposits of UGX 100,000 each. A preparer brings the first 90 valid receipts. The ledger expects 100, so the review stops. The preparer can retry with all 100. The proposed increase is UGX 10,000,000 if the savings rules pass and the previous total was zero. The public total stays unchanged.

1. **Check the starting point.** Use the register from the last reconciled report and the public savings balance. Check the report number, the SACCO's registered account, the active committee preparer and the register authorization. Missing checkpoint state blocks review. An authorised operator must investigate missing records before recovery.
2. **Save the cutoff.** At the scheduled month, the ledger saves its current register after checking all deposit and repayment receipts and the prior history. One review can be open at a time. A failed attempt leaves the earlier state intact.
3. **Check again during review.** If receipt 101 arrives, include it in the current history for verification. Only receipts through 100 enter this calculation. Substituting different receipts that add up to the same figure still fails.
4. **Carry forward.** A preparer can close a review with a private reason. Its version expires, the month cannot be reopened and no receipts become reported. The next review includes all unreported savings.

### Restarting safely after a device failure

Suppose a computer backup shows UGX 7 million already reported. The live SACCO record shows UGX 10 million. The older computer must stop. It could otherwise count UGX 3 million twice. Even if the amounts match, the backup might reopen a review that the committee already closed.

The [private record](core/src/transition/register/savings/checkpoint/recovery.rs) saves the previous reporting position, the receipt history fingerprints and counts, the review month and version, the active preparer and the latest hold. Each version uses 359 bytes before protection. It contains no receipt list. Keep the complete private deposit and repayment histories separately.

1. Obtain the current SACCO and register records and the latest trusted checkpoint fingerprint independently of the backup. Keep the fingerprint private. Never choose a copy by its filename date.
2. Restore the protected checkpoint that matches the fingerprint. Check the preparer's current authority, the registered account, public savings total, report number, complete receipt history and saved cutoff. A mismatch stops the review. Never set up a new register or a zero balance to clear an error.
3. Resume an open review at its saved version. Later receipts stay pending. A closed review stays closed. Carry all held receipts into the next scheduled review. Recovery itself publishes nothing.
4. If the trusted fingerprint, protected records, keys or receipts are unavailable, pause reporting. Recover the missing evidence from independent custodians and reconcile it with the finalized ledger before resuming. A replacement preparer cannot automatically take over an open review.

**Local pilot limits.** The [Linux storage adapter](src/checkpoint_store.rs) writes and syncs a protected copy before advancing a separate private fingerprint under a writer lock. If a save is interrupted, reopen both stores and verify the current fingerprint before retrying. Provision once in new dedicated storage, with one separate trusted location per SACCO and deployment. Keep it outside the directory and backup process used to restore checkpoints. Different folders alone do not protect against rolling back the entire device.

The [restart test](tests/savings_checkpoints/recovery.rs) uses fictional records and a test storage wrapper without encryption. The host must supply authenticated encryption, managed keys, independently protected current fingerprints and verified ledger reads before use with member data. The [test ledger](tests/savings_checkpoints.rs) simulates authorization and the schedule. Restoring both a stale checkpoint and its matching fingerprint can hide changes when the public position is unchanged. The local approval test verifies signatures on a private report. Live wallet integration, statement reconciliation, disclosure checks, escalation and publication remain separate work.

### Who can approve a savings report?

Suppose five people save UGX 500,000 in total. The treasurer prepares a report. A different authorised committee member checks the receipts against bank or Mobile Money statements in both directions. If that reviewer recorded even one of the savings payments in this group, choose another eligible reviewer or hold the report. A share payment, a saving already reported or a payment after this cutoff does not count towards this conflict. Supervisors and auditors have no approval role.

1. **Prepare.** Calculate the total again from the frozen receipts. Stop if the group fails the five-member or 40% rule. Check the statement evidence, linked identities, unresolved disputes and what other published information might reveal. Two accounts alone cannot prove that two different people control them.
2. **Sign privately.** Both people check the same month, previous total, increase, closing total, report number, signing accounts and supporting evidence. They confirm that the statements match and the figure is safe to share. Each signs in their own role. A signature for preparing the report cannot double as the review signature. A changed amount, checkpoint, signer, network or evidence needs fresh signatures.
3. **Record once.** The ledger checks both signatures and the current committee roles together. A successful approval leaves public totals and receipt cutoffs unchanged. Later payments remain pending. A hold closes this version and makes the signatures unusable for the next review.
4. **Recover.** Keep the exact private report, evidence, random value and both signatures in protected storage. A saved approval marker alone cannot confirm approval. After a restart or a lost response, restore the report and signatures and check them against the ledger again. If anything is missing or inconsistent, stop. Never publish the private preview or use its signatures as permission to send money.

The [approval rules](core/src/transition/register/savings/checkpoint/approval.rs) rely on the host for current ledger reads, fresh private randomness and fingerprints of completed checks. The [local LOGOS signature verifier](client/src/savings_signatures.rs) checks the keys and signed messages. The [tests](client/tests/savings_approvals.rs) use fictional accounts and simulated evidence. They exercise real local signatures without accessing any live wallet. The 359-byte private record uses `SAV1` for ordinary checkpoints and `SAV2` for an approved review.

### What happens when we publish?

**Atomic means both changes happen together or neither happens.** In the example above, report 9 changes the public savings figure from UGX 8 million to UGX 10 million. At the same time the private book remembers that receipts through 45 have been counted. This records payments already made elsewhere. It moves no money.

- **Before saving**, the [local publication code](core/src/transition/register/savings/checkpoint/approval/publication.rs) checks the current committee, both signatures, the registered book, the scheduled month and the full receipt history again. A changed book or balance during saving stops the update. Reload and check again.
- **After saving**, the public record shows the SACCO, report number, previous report reference, month, rule version, increase, total and a code linking this result to the exact signed review. The code uses a private random value. The report leaves out individual amounts, member names, receipt details and private review notes.
- **If the reply is lost**, look up the same report. An exact match returns the saved result without adding anything. If the same number carries a different approval, stop and investigate. Receipt 46 stays pending even if it arrived while the team was checking report 9.
- **At month end**, the old summary action is blocked for a SACCO marked for this pilot, even after a savings release. A savings report alone cannot certify that every category has been checked.

The [local tests](client/tests/savings_approvals/publication.rs) simulate one writer with exclusive access. The host keeps the report history, latest completed review version and checkpoint together in memory. Never rebuild that history from an old backup or use the private checkpoint file alone to resume publication. Power loss, durable recovery of both sides and settlement in the Logos Execution Zone (LEZ) still need separate testing. No live posting instruction is enabled.

The local pilot needs the complete history from zero, even with a reconciled opening balance. It accepts at most **128 deposit and repayment records combined**, including previously reported entries. The [capacity test](core/src/transition/register/savings/tests.rs) measured 45,956 bytes for a single list of 128 maximum-size deposits including its length. This excludes the rest of the transaction. Larger histories require a separate design and measurements in the proving environment.

## Can LEZ publish savings and mark receipts together?

**Keep live submission disabled.** The Logos Execution Zone (LEZ) can validate a private change and public changes as one transaction. A separate [test guest](methods/guest/src/bin/savings_probe.rs) and [local settlement test](client/tests/savings_approvals/mixed.rs) exercise this path with fictional data.

### How the mixed savings experiment works

Five members save UGX 500,000 together. After the committee approves November's group, another member saves UGX 70,000. That payment waits for December. The next five payments add UGX 500,000. The table below is for training. Only the grouped figures belong in the public report.

| Fictional report | Already reported | Increase | New public total |
|---|---:|---:|---:|
| November 2026 | UGX 0 | UGX 500,000 | UGX 500,000 |
| December 2026 | UGX 500,000 | UGX 570,000 | UGX 1,070,000 |

1. The test starts with a private register, an approved checkpoint fingerprint, a public savings balance of zero, a reporting month and a read-only link between the SACCO and register. The local host checks the two private approval signatures. The full protected checkpoint and receipts must remain available off the public ledger.
2. The guest checks the approved history again. The private update preserves the current book and replaces the checkpoint fingerprint. Public actions check the register link, update the SACCO and create a numbered report once. A changed opening or occupied report address must stop the whole operation.
3. Before signing, compare every public action with the expected accounts, programs and exact effect bytes. The two committee accounts are visible. The public update includes a fingerprint of the opening, the increase and the result. The public report includes an opaque approval reference. Individual receipts and the private register address must stay off that list.
4. The test decrypts the proposed private output and checks its fingerprint before both committee keys sign the LEZ message. After settlement it verifies that the new private record is in the ledger and that the public report matches. Only then does it try the next review using the local checkpoint copy.

December uses the actual encrypted November result, opened with the test viewing key. The guest checks that the new entries extend the same private book. It reconstructs the next review from November's saved checkpoint and compares it with the approved report. The late payment enters December exactly once. The reporting month advances to January 2027.

### What if two devices submit or a reply goes missing?

- **Two devices submit December.** Each prepares a separate signed transaction from November's closing position. The test tries both arrival orders on separate copies of the same starting ledger. The first succeeds and the second fails in each case. Even signing again with updated transaction counters cannot reuse the old private input.
- **The reply is lost.** Keep the signed request and protected checkpoint copy. Read the numbered report, current public balance, upcoming month and register link. Decrypt the saved transaction's private output and verify that its fingerprint matches both the ledger and the protected copy. Only then update the local reporting record. Repeating that check leaves the balance unchanged.
- **The backup is stale.** A November record can still exist after December closes. Its existence alone cannot establish the latest position. Stop when the public position, approved history or private record disagrees. Never create a replacement register to get past this check.

The negative tests deliberately trigger guest errors. They include missing and repeated receipts, a changed opening, a removed reviewer, an occupied report address and an ordinary public call. Rejected transactions must leave the entire local LEZ state unchanged.

### What if a month is quiet or the group is too small?

The [local waiting-month test](client/tests/savings_approvals/mixed/quiet.rs) continues from December's encrypted result. These fictional figures are for private training only.

| Month | What happened privately | Last public savings total |
|---|---|---:|
| January | Two members saved UGX 220,000 together. Hold their payments. | UGX 1,070,000 |
| February | Nobody added savings. Both January payments are still pending. | UGX 1,070,000 |
| March | Three more members added UGX 280,000. All five passed review. Publish UGX 500,000 once. | UGX 1,570,000 |

The calendar advances every month. Only March uses the next report number. The private checkpoint changes even in February, so the January backup cannot stand in for February's record. Under the pilot rules the committee should alert the chair privately after the second consecutive hold. The guest sends no notifications.

The test also starts again from December with a completely empty January. It compares the two versions of January. Both produce identical public actions and equal message lengths. No public amount, receipt count or reason for waiting is added. The encrypted transactions themselves differ. Timing, signer identities and other outside information may still reveal clues.

This isolated program starts with a preloaded approved November checkpoint. It appends synthetic receipts during settlement. It automatically carries empty groups and groups that fail the numerical privacy checks. A group that passes those checks still needs human review before release. The test simulates a lost reply by reading back a saved transaction while retaining the private history and local approval state. It does not simulate a device losing its files, a missing winning transaction or network finality. The development proofs cannot be used in production. No live wallet route is enabled. Never send private inputs publicly to test a rejection.

To reproduce in the configured Ubuntu development environment, run these commands from `programs/` with the existing local RISC Zero tools and target directory.

```sh
export RISC0_DEV_MODE=1
cargo build --locked -p sacco_ledger-methods
export PROBE="$CARGO_TARGET_DIR/riscv-guest/sacco_ledger-methods/sacco_ledger-guest/riscv32im-risc0-zkvm-elf/release/savings_probe.bin"
cargo test --locked -p sacco_ledger_local_client --test savings_approvals mixed_grouped_savings -- --ignored
```

Suppose report 9 would raise savings from UGX 8 million to UGX 10 million. The private calculation proves which receipts qualify. The public side must still check that the official total is UGX 8 million and that report 9 is next. If the official figure has changed, the transaction must fail. A prepared proof alone is never a receipt for publication.

### What the ledger can do

The SACCO dependency is pinned in `programs/Cargo.toml` line 19 and `programs/Cargo.lock` lines 860–870. The source references below use LEZ v0.3.1, revision `1a003bfbfb89fcf987f62975cd08a401169e1b8c`, under `lee/state_machine/`.

| Question | Finding and source |
|---|---|
| Can both sides succeed or fail together? | The private execution defers public changes. Settlement checks signatures, nonces, proof, fresh commitments and unused nullifiers. It stages public changes against the current accounts. Only a successful result reaches the state update. See `core/src/execution_state.rs` 434–461, `src/validated_state_diff/mod.rs` 344–424 and 556–606, and `src/state/mod.rs` 287–310 and 322–332. This describes a state transition. Disk crash recovery and network finality require separate evidence. |
| What stops a replay? | A nonce is a signer's transaction counter. A nullifier marks a private input already used. Neither tells the SACCO whether a newly signed request repeats an earlier business report. Keep the private cutoff, exact signed approval, public sequence and write-once report. See `src/validated_state_diff/mod.rs` 344–375 and 405–424. |
| Which details are exposed? | Public account IDs and effect bytes travel in the message. Private actions contain a nullifier, root, commitment and encrypted output. Never infer a receipt-to-output link from their order. See `src/privacy_preserving_transaction/message.rs` 16–32 and `core/src/circuit_io.rs` 228–246. |
| Does an authorised account prove private routing? | No. The execution engine classifies an account without a matching private witness as public. The planner gets account identity, authorisation and program metadata without a private flag. See `core/src/execution_state.rs` 228–252 and 297–355, and `core/src/program/mod.rs` 58–76 and 115–147. An ordinary public transaction also has authorised accounts, as shown in `src/validated_state_diff/mod.rs` 218–242. |

### What the SACCO must provide

1. **Use one proposal.** Derive the public increase, month, previous total, next number and approval binding once. Verify the frozen history privately. At settlement check the same proposal against the live SACCO and its authorised signers. Verify the existing register binding without rewriting it. Keep the public report at a deterministic address and refuse overwrites.
2. **Keep the request private from the start.** Require a direct call with the expected private register witness and authority. Reject a missing or substituted witness, an unexpected public action or a public submission before signing. Test that the ledger also rejects attempts that bypass the wallet. Never place receipts or review evidence in public effects, logs or errors. Rejection cannot undo disclosure.
3. **Keep the minimum authoritative state on LEZ.** Prototype a compact private checkpoint reference with a recoverable protected copy of the records. The current private checkpoint alone uses the pilot's full 359-byte allowance. Measure the encrypted account before choosing its layout. See `core/src/transition/register.rs` 11–13 and `core/src/transition/register/savings/checkpoint/recovery.rs` 13–39, relative to this guide.
4. **Recover from the finalized result.** If the reply is lost, compare the exact saved report with the finalized public record and reconcile the latest private position. If either is unavailable or they disagree, pause. Never use a local “sent” flag to advance the cutoff. Keep backups of receipts, approvals and keys even if LEZ handles settlement.

### Evidence required before enabling publication

The local publication function uses exclusive memory in `core/src/transition/register/savings/checkpoint/approval/publication.rs` 90–104 and 150–208. The separate development guest test uses synthetic witnesses in `client/tests/private_deposit.rs` 1–2 and 31–93. The upstream failure test in LEZ `src/state/tests/privacy_preserving.rs` 287–354 checks an unchanged public state and an unused private initialization nullifier after a later public effect fails. It does not exercise savings.

**Local verification, 28 December 2026.** The reduced LEZ workspace passed all 19 tests in `state::tests::privacy_preserving`, including the rollback case above, altered effects and successful settlement against current state. A separate test rejected reuse of a private account's initialization marker with “Nullifier already seen” (`src/state/tests/circuit.rs` 1094–1162). These 20 development-mode tests use synthetic data and cannot certify production proofs, the sequencer, or duplicate savings report handling. The local build uses a reduced workspace and lockfile. The inspected settlement and rollback source files matched the pinned revision.

For each rejected transaction compare the entire LEZ state before and after the attempt. The following checklist includes further tests needed before rollout.

| Test | Required result |
|---|---|
| Correct release, lost response, then competing approvals for the same opening | Exactly one report and one increase. A matching retry returns the saved result. Conflicts stop. |
| Proof prepared, then public total or role changes, or the report address is already occupied | No publication changes on either side. Preserve the competing change. |
| Missing witness, ordinary public request, wrong register or modified public effect | Reject. Inspect the serialized message before signing to check for private data. |
| A late receipt arrives or the wallet restarts | Preserve the approved boundary and later entries. Rebuild from the current register and renew signatures where required. |

## Local share capital and savings pilot

Savings are money a member saves. Share capital is money a member puts into ownership of the SACCO. If someone saves UGX 100,000 and buys UGX 50,000 in shares, the private register keeps two separate entries. Neither individual amount belongs in a public report.

Think of two bookmarks in the same payment book. Each marks the last payment of its kind that the SACCO has reported. Before using either bookmark, the program checks the complete recorded history. Confirming a payment adds no money. Leaving out an accepted entry fails the check. A payment arriving after the group is frozen waits for the next review.

Each group needs at least five distinct members. All payments from one member together can make up at most 40% of that group's increase. The preparer and independent reviewer sign the review and settlement. They can withhold either group or both. They must check outside information, including figures that would let someone subtract visible savings from a combined total to learn hidden shares. This pilot publishes no combined deposit figure.

The local test starts with zero reported balances and uses fictional payments. All figures are in UGX.

| Review | Reported savings to date | Reported shares to date | What happened privately |
| --- | ---: | ---: | --- |
| 1 | 500,000 | 0 | Five savers qualified. Only two members had bought shares at the cutoff. |
| 2 | 500,000 | 500,000 | Three more share buyers brought the group to five. Two new savers waited. |
| 3 | 500,000 | 500,000 | Both groups met the number rules. The joint privacy review held both. |
| 4 | 1,000,000 | 1,000,000 | Reviewers cleared both groups. No new payments were needed. |

An unchanged public balance tells you only that no increase was published. The private explanation in this training example stays out of public reports.

The Logos Execution Zone (LEZ) runs the private checks and public updates together at settlement. If the second report cannot be saved, neither balance changes and neither bookmark moves. The two report sequences advance independently.

This is a separate local development test using `capital_probe` and a fresh register. It does not migrate earlier savings reports, generate secure production proofs or submit live payments. People still have to compare the register with provider statements and assess what outsiders might already know. The program cannot detect a real payment that nobody recorded without that outside evidence.

## Local paired loan pilot

A **disbursement** means the SACCO recorded that a borrower received the loan money. Approving a loan alone adds nothing. A **repayment** reduces the amount still owed on that loan. The pilot counts principal only. It records what happened outside the ledger and moves no money.

Imagine two pages in one book. One lists money lent and the other lists principal paid back. Reviewers draw a line across both pages at the same time. Each page needs at least five distinct members in its pending group. No member can account for more than 40% of either group's increase. Several payments from one person count together. Each repayment must match the loan and borrower and fit within the remaining principal.

Both groups wait if one is empty, too small, too concentrated or unsafe to disclose. Reviewers also check what the **difference** could reveal when combined with other information. Both reports use the same review month and report number. The public sees neither the reasons for a hold nor a list of borrowers.

The six fictional reviews below start with no earlier loans. The last column explains the test privately.

| Review | Reported lent to date (UGX) | Reported repaid to date (UGX) | What happened privately |
| --- | ---: | ---: | --- |
| 1 | 0 | 0 | Quiet month. No report issued. |
| 2 | 0 | 0 | Five loans were recorded. Two repayments came after the cutoff. |
| 3 | 0 | 0 | Only two borrowers had repaid by the cutoff. Three more repaid later. |
| 4 | 0 | 0 | Both groups met the number rules. The privacy review held the pair. |
| 5 | 500,000 | 100,000 | Reviewers cleared the pair. A later loan and repayment waited. |
| 6 | 1,000,000 | 200,000 | The late entries joined four more loans and repayments. |

At review 6, the **reported outstanding principal** is UGX 1,000,000 minus UGX 200,000, or **UGX 800,000**. Use the two figures from the same completed report. Never treat a held month as proof that nobody owes money. A SACCO with earlier loans would first need a verified opening history.

This loan-only scenario uses a fresh register. A quiet loan category can delay publication for several months. Reviewers still need provider statements and local knowledge to assess disclosure risks.

## One review for all four categories

Imagine one confidential payment book with four bookmarks. The bookmarks show how far the SACCO has reported savings, shares, loans paid out and repayments. The preparer and reviewer agree on one cutoff for the whole book. Every later payment waits for the next review, even if it arrives before publication.

The local LEZ pilot uses two signed steps. First it freezes the payment history and review decisions. Then it checks that approval again and saves the selected reports together. Both steps use the same register. The pilot checks for reused payment references, request IDs and receipts across categories.

These are cumulative **reported** totals in UGX from a fictional SACCO starting at zero. The explanations are private training notes.

| Review | Savings | Shares | Lent | Repaid | What happened privately |
| --- | ---: | ---: | ---: | ---: | --- |
| 1 | 500,000 | 0 | 0 | 0 | Shares and repayments were held. The loan pair waited together. |
| 2 | 500,000 | 500,000 | 500,000 | 100,000 | Savings waited while the other three groups cleared review. |
| 3 | 500,000 | 500,000 | 500,000 | 100,000 | The combined figures could reveal too much. Reviewers held everything. |
| 4 | 1,000,000 | 1,000,000 | 1,000,000 | 200,000 | All four groups cleared review. Each pending payment counted once. |
| 5 | 1,000,000 | 1,000,000 | 1,000,000 | 200,000 | Quiet month. No new report or payment was added. |

**A privacy hold** decides which groups can be included before publication. Savings and shares can clear separately. Loans and repayments always clear together. A joint privacy concern blocks all four. The pilot publishes no overall sum or reason for a hold.

**A failed settlement** cancels the whole attempted update. If LEZ cannot save the fourth report, even the first three totals and all private bookmarks stay as they were. The approved group can then be retried against the unchanged state.

This is a development test using synthetic entries and a fresh register. It does not migrate earlier pilot accounts, connect to live payments or produce production proofs. Reviewers must still reconcile outside records, verify who controls the signing accounts and check what other information could reveal. The pilot needs the complete bounded history, so it cannot yet serve a growing live payment book.

## Implementation proposal for the ledger team

All new records, actions and checks in this section are proposed. No grouped posting instruction was found in the inspected ledger. The source notes below identify the existing pieces.

### State and privacy boundary

- **Private register.** Extend the existing register in place. Preserve all receipt counters and fingerprints. Add a version tag, four last-published receipt numbers, four matching report numbers, a monotonically increasing review version, an active flag, a policy version and one private fingerprint of the frozen review. Permit one active review per SACCO. Include the full private checkpoint record in the proving request and verify it against the saved fingerprint. Keep an encrypted, recoverable copy for reviewers. A fingerprint cannot restore lost receipts.
- **Size estimate.** The current fixed fields total 160 bytes, using 32 for the SACCO, 32 for the deposit fingerprint, 16 for deposit counts and 80 for two other count-and-fingerprint pairs. Proposed extra bytes are 1 + 32 + 32 + 8 + 1 + 4 + 32 = 110. Estimated total 270, leaving 89 of the current 359-byte single-shard allowance. This is arithmetic only. Serialize the actual layout and encrypted account in tests, including any extra shards. Keep receipts and evidence outside this header. Accept only explicitly versioned formats or exact legacy lengths after migration checks. All writers must preserve the new fields. Reject resets, unknown layouts and truncated inputs.
- **Public reporting state.** Derive one reporting address from the program and SACCO with a dedicated versioned seed. Require its existence after a one-time approved activation. Store policy version, latest checkpoint, per-category report numbers, coverage and last public report identifiers. Use deterministic, write-once public report records for retry lookup. Never accept a substitute reporting address or register. Preserve the existing public register binding and verify it on each operation. Public report numbers count releases, never individual receipts.
- **Private review.** Bind the program, chain context, SACCO, registered account, policy, review version, checkpoint, opening and ending counts, history fingerprints, complete group membership, totals, review evidence and intended signers to one canonical private record. Seal the exact reviewed version with a fresh high-entropy random value and a versioned digest. Never expose an unsalted fingerprint of a small amount, receipt set or identity. Store the evidence and random value privately. Reviewers must be able to recompute the binding before signing.
- **Public payload.** Publish only approved category increases and resulting totals, coverage, public sequence and previous report reference, approved policy version and the opaque public approval binding needed to verify the signed version. Expect the public SACCO, reporting accounts and signer metadata to be visible. Never include individual amounts, receipt ranges or counts, member lists, references, raw private history, private register address, statement details, or a private reason for withholding. Check events, errors, logs and transaction previews too.

### How the two sides must agree

**Freeze.** Require the current bound register and its private authorization. The private transition compares the supplied end counts and fingerprints with its actual state, saves the checkpoint binding and increments the review version. At publication, reconstruct the frozen prefix and compare it to that binding. Check current counts are at least the frozen counts and validate the suffix against the live fingerprints. A review cannot replace another active review. The public side checks current SACCO authorization and the scheduled checkpoint. A carry or cancellation closes that review without advancing a payment cutoff, invalidates its approvals and preserves every pending entry. Require an authorized, recorded reason privately. Reject a second attempt to choose a different boundary for the same checkpoint. On recovery, reconcile the active version before permitting a new one.

**Review and sign.** Require direct calls, the correct program and distinct account roles. Derive the expected private account from its descriptor and check its authorization. Validate current active, verified SACCO membership of both signers at settlement. The private check compares the reviewer against every included recorder. Require two distinct humans operationally too. An account ID alone cannot establish who controls it. Recheck policy and roles on any delayed submission. Do not assume the existing loan and expense approval threshold automatically applies to reports. The reviewer attests to statement matching and outside disclosure risks. The program checks the on-ledger history and numeric rules.

**Settle.** Build one mixed Logos Execution Zone (LEZ) transaction. A shard is the part of an account owned by this program. The planner can give the same proposed public increases, release set, sequence numbers and approval binding to each relevant shard. It must never take separate private and public amounts.

| Target | Required check and change |
|---|---|
| Bound private register | Verify active review, frozen history and the approved exact group. Recompute sums and member shares. Require exact equality with the proposed increases, release set, prior boundaries and next report numbers. Advance only released categories to their frozen cutoffs. Preserve later receipts, held entries and all live history. Consume the review version once. |
| Existing public binding | Check the program-derived address and the commitment to this SACCO and private register. Never enroll or overwrite during reporting. |
| Public SACCO | Check both authorized signers, status, policy and expected opening public totals. Add each allowed increase with checked integer arithmetic in one SACCO effect. Leave expenses untouched. Reject mismatches, overflow and an invalid aligned loan balance. |
| Public reporting account and report records | Check the previous public report and next consecutive number per released category. Reject stale, skipped or reused report numbers and invalid coverage. Write immutable outcomes and advance the matching public state together. |

The public SACCO cannot independently read the private receipts. The private check must recompute the increase inside the proved execution. The signed public actions must be the ones bound to that execution. The public policy version must select the same fixed rules used by the private check. Reject versions the program does not recognize. Validate the private review binding against the exact public proposal and both signers. A wallet must refuse missing witnesses, an unexpected public action, the wrong program, or any fallback to ordinary public submission **before signing or broadcasting**. A failed transaction may still reveal its public payload. Review disclosures before submission.

For a paired loan release, require both nonempty sides to pass independently in the same transaction. If one side alone has activity, carry both sides under the conservative pilot rule. If both are empty, certify coverage privately without publishing a zero payment report. If no category is eligible, carry without adding any amount or advancing any report number. Never infer a zero balance from a held category.

Two competing releases must consume the same previous private state and public sequence. Only one may settle. If a receipt arrives while a proof is being prepared, reload the current register, preserve the frozen boundaries and later entries, and rebuild against the new state. Recheck the approved version and obtain fresh signatures. Do not advance a local cutoff on a submitted or timed-out request.

**Close and recovery.** Block the old three-account summary route from finalizing an activated SACCO without checking the canonical reporting state. Require a private coverage and reconciliation check for the same scheduled checkpoint, including empty categories, plus public validation of the exact snapshot. Keep provisional notices separate from write-once final labels. Prevent arbitrary backdating, duplicate labels and a second summary path. Check the existing label limit before rollout. On key loss or rotation pause publishing until the replacement can reconstruct the same finalized register, history, pending set, active review and public report chain. A missing register must never trigger fresh enrollment.

### Capacity and implementation order

1. Start with a pure savings calculation and synthetic histories. Reconstruct the combined deposit history, filter savings only after verifying it, and compare every sequence and sum. Use a hard, measured input bound. If the complete history exceeds the bound, stop safely. Never process a convenient prefix.
2. Prove the private check, two independent approvals, public update, read-only binding check, retry recovery and summary protection together in a local prototype. Keep real submission disabled. Do not enable any category until the old route cannot bypass controls.
3. Extend to shares and the paired loan categories. For scale, verify ordered private pages that carry the preceding fingerprint, next expected position, cumulative sum and authenticated per-member subtotals across pages. Bind every page to one frozen version. Verify the final counts and fingerprints against the frozen record. Keep source deduplication across pages. Page boundaries cannot reset the member or duplicate checks. A separate indexed history design is needed to reduce existing full-history work during payment recording. Measure cost, size and contention before selecting page limits.
4. Run the tests below against the planner, shard transitions, public client guards, serialized interface, compiled guest and actual settlement. Development proofs and an in-memory rollback test alone cannot qualify a release. If the binding, private routing, signer review or atomic failure tests cannot be demonstrated, keep publication disabled and report the gap.

### Minimum acceptance tests

| Scenario | Required outcome |
|---|---|
| Receipts 41–45 in the example, opening UGX 8,000,000 | Exactly one UGX 2,000,000 increase. Closing UGX 10,000,000. No individual details in public actions. |
| Missing 43, repeated 42, changed amount, reordered entries, forged history or abandoned boundary | Reject. Both public and private state remain unchanged. |
| Receipt 46 arrives during review | Preserve it as pending. Rebuilding cannot silently include it. |
| Five receipts from one member, four members, 40% exactly, one unit over the cap, two accounts controlled by one person | Hold the first two. Equality passes only the numeric cap. Hold the excess and unresolved linked identities. |
| Interleaved savings and shares, confirmed deposit, deposit reused as repayment, member split across pages | Verify the full stream, count acceptance once, reject reuse and combine member contributions before the cap. |
| False public increase, wrong prior total, overflow, swapped binding, missing private witness, ordinary public call or wrong signer | Reject before disclosure where possible. No amount or boundary advances. |
| Two devices, lost response, duplicate or skipped report, approval changed after review | One finalized result at most. Recover by public report number. Require fresh review for any change. |
| Private checks pass but public settlement fails, or private state is stale | No public increase, no consumed cutoff and no final report. Verify on the real settlement path. |
| Quiet month, held loan category, unsafe complementary total, missing statement or unmatched reversal | Protect related values, carry the complete pending set and block final close. No public reason or count. |
| Unknown opening balance, lost history, old client, restored backup or rotated key | No re-enrollment or replay. Resume only after matching private boundaries and public results. |

## Source notes for reviewers

Line references describe the local prototype at review time. Paths below are relative to `programs/sacco_ledger/` unless stated otherwise.

| Current evidence | Files and lines |
|---|---|
| Public counters, roles, summary fields and instruction list | `core/src/lib.rs` 22–29, 82–111, 216–275, 406–424. Approver and supervisory roles are separate in `core/src/transition/sacco.rs` 64–111. |
| Expense updates and the current summary check | `core/src/transition/sacco.rs` 10–26 and 187–224, `core/src/transition/summary.rs` 9–23 and `src/plan.rs` 639–670. Only unmarked SACCOs can still use the old summary action. The tests seed an already published value and allow out-of-order labels in `tests/period_summary.rs` 8–33 and 84–104. |
| Receipt numbers, shared deposit history and private register binding | `core/src/transition/register.rs` 11–40, 98–112, 131–183, 187–205, 225–246, 299–330, 353–389, 489–533 and 549–607. Original receipt reconstruction is in `core/src/transition/deposit.rs` 25–32. |
| Current payment planning, account checks and individual shard transitions | `src/plan.rs` 217–279, 438–489, 495–554 and 674–713, `src/apply.rs` 6–53 and `core/src/transition/sacco.rs` 129–164. The member and payment fields are in `core/src/lib.rs` 150–174. |
| Local test boundaries | `tests/private_routing.rs` 1–37, `tests/support/mod.rs` 141–172 and `../../modules/sacco_core/privacy/README.md` 297–342. |
| LEZ source inspected in the local spike | The dependency is pinned in `../Cargo.toml` 18–23. Relative to the spike's `lee/state_machine/`, see `core/src/account.rs` 240–245 for account width, `core/src/program/mod.rs` 58–76 and 140–147 for planner metadata, `core/src/execution_state.rs` 228–255 and 443–460 for witness routing and deferred public effects, and `src/privacy_preserving_transaction/message.rs` 23–32 for public fields. |
| Settlement mechanism to test | In the same LEZ tree, `src/validated_state_diff/mod.rs` 344–424 and 553–595 check signatures, proof and freshness and process public effects. `src/state/mod.rs` 322–332 applies a validated result. These references describe the mechanism. The proposed reporting flow has not run against it. |

The earlier Option B proposal is in the separate privacy design worktree, `docs/phase4/design-decisions.md` 111–151. Its controls informed this draft. Its descriptions of the older individual counters predate the current private ledger changes.
