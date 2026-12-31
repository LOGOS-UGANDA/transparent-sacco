# Who holds the SACCO’s keys and what to do when someone leaves

**Option C design, pending implementation.** The local pilot uses a single wallet host. Supervisors receive filtered views from that host and do not have their own viewing key. Do not use this pilot with real member records.

**Phase 4 draft for [Issue #6, condition 5](https://github.com/LOGOS-UGANDA/transparent-sacco/issues/6#issuecomment-6549122229). For practice with invented records only.** The treasurer and credit committee are the proposed custodians. The Supervisory Committee reviews records. These keys protect the SACCO’s record book. The ledger does not hold members’ money.

The **Group Master Secret (GMS)** is a secret shared among the custodians. Each custodian gets a complete copy in a locked package called a seal. Each can derive the same account keys with the correct account details. Two signatures on a handover form are an office safeguard. Sharing this secret does not make the software require two people to open records.

**Stop before using real records.** The wallet code examined saves the group secret, the key used to open sealed packages and cached accounts in a JSON file. This save path does not encrypt the file. A password prompt elsewhere is insufficient evidence of protection. A lost device or an exposed backup could reveal records. See evidence A and B below.

## 1. Prepare the record book

**POLICY DECISION (not enforced by code)**

- Put the names of authorized custodians, their roles, a group label and a key version in a restricted register. Name a second person to verify each handover. Do not put secrets, recovery words, sealed packages or member balances in the register.
- Require protected devices, encrypted wallet storage and encrypted backups before live use. Check that logs and crash reports exclude private records and keys. Have a person independent of the operator verify these protections. If the checks fail, stop.
- Agree who may authorize recovery. Treat anyone able to open a recovery package as a full custodian. Keep the recovery role separate from the auditor.
- Practice on an empty test group. The [OWASP key management guide](https://cheatsheetseries.owasp.org/cheatsheets/Key_Management_Cheat_Sheet.html) describes the storage and compromise risks behind these precautions.

## 2. Create the group and hand over access

| Step | What the treasurer and custodian do | Basis |
| --- | --- | --- |
| 1 | The treasurer creates a group under a fresh label. The wallet generates the secret. | A, C |
| 2 | Each recipient creates a dedicated sealing key pair in their own wallet. They share only the public part. The secret part opens their package. | C |
| 3 | Confirm the recipient’s identity and compare the full public key through a second trusted channel. Stop if the two copies differ. | POLICY DECISION (not enforced by code) |
| 4 | The inviter seals a separate copy for each confirmed public key. The recipient uses their own wallet to open the package and join under a fresh label. | A, C |
| 5 | Deliver packages privately. Never send the raw group secret, share screenshots of secrets or copy them into tickets. If opening fails, check the intended recipient and issue a new seal. | POLICY DECISION (not enforced by code) |
| 6 | Using the same agreed test account identifier, compare the resulting account ID privately and verify the test record. Record the handover outcome and key version. Stop on any mismatch. | D for account creation. POLICY DECISION (not enforced by code) for verification and recording. |

## 3. Give auditors the smallest possible access

**POLICY DECISION (not enforced by code)**

- Never invite an auditor to the custodians’ group. Never give them the GMS, the full wallet file, a recovery package, or authorization or update secrets.
- The proposed reader would receive only the approved accounts’ viewing secrets and the public information needed to find the right records. A viewing secret can open a matching encrypted note. The existing wallet also uses another secret to track changes. A complete viewing-only reader has not been demonstrated (evidence E).
- Test with invented records. Have an auditor find the latest entry after several changes, check a missing entry, fail to open an unrelated account, and fail to approve or change a record. Check the reader has no write credentials. If it needs a stronger key, stop and request technical review.
- When the auditor leaves, disable access and stop issuing viewing secrets. If the old secrets could open later records, move future records to fresh keys under the handover procedure. Previously copied records may remain readable.

## 4. Prepare for loss before it happens

**POLICY DECISION (not enforced by code)**

1. If the SACCO approves an independent recovery arrangement, seal a copy for a dedicated recovery recipient using step 2. Store the sealed copy separately from the protected device or key that opens it. Require two named people to authorize access. Test this arrangement. The wallet does not establish that two people are technically required.
2. Protect a separate inventory of group versions, account identifiers, account types and any program details needed to find the records. Include approved reporting cutoffs and outstanding receipts. A secret alone is not a complete inventory.
3. Practice recovery on a separate protected device using invented accounts. Check the recovered account IDs, the latest known balances and the last published group. Check that the first pending receipt is the expected next one. Record success or failure without recording any secret. Repeat after each change of custodians or keys.

## 5. Respond to loss, departure or suspected copying

**POLICY DECISION (not enforced by code)**

| Situation | Action |
| --- | --- |
| One custodian loses access, another still has it | Suspend the lost device’s access. Verify the replacement custodian and device. A remaining holder can prepare a new sealed invitation (C). If someone may have copied the old secret, rotate the group too. |
| A custodian leaves or a device may have leaked a key | Stop new entries under the affected group, suspend the person’s operational permissions and follow the rotation steps below. Removing the local wallet label only removes that wallet’s entry (F). |
| Every working copy is lost but a tested recovery package and its opening key survive | Obtain the required approvals, recover in isolation and verify against the inventory. Rotate if compromise is possible. Never overwrite the only remaining copy. |
| No usable copy or recovery key survives | Stop affected updates. Escalate to the committee and document what is inaccessible. No reset for a lost random GMS was found. Do not rely on wallet recovery words alone (A, B). Reconcile independent statements and receipts. Any approved replacement book must show its opening figures and unresolved gaps. It cannot unlock the old records. |

### Rotate without counting receipts twice

**POLICY DECISION (not enforced by code)**

1. Name the outgoing and incoming custodians. Freeze submissions, resolve uncertain retries against finalized records, and privately record the last accepted receipt and the last published group for each category.
2. Create a fresh group under a new label. Seal copies only for continuing custodians and the approved recovery arrangement. Sending the old secret again does not exclude its former holders.
3. Have the technical team prepare replacement private accounts. The new keys can produce different account IDs (D). No automatic migration or remote revocation was verified. Keep the old records available for authorized reconciliation. Do not reopen writes until the replacement path has been tested.
4. Compare balances, loans and receipts with independent records. Carry forward every unpublished entry once with its original identity and reporting status. Never enter an opening balance as a fresh deposit. Check the last published total is unchanged.
5. Test that old credentials cannot update the replacement records or open new notes. Confirm the new auditor path and recovery package. If any check fails, keep writes paused and investigate. Otherwise authorize only the new writer and record the cutover. Historical copies and old keys cannot be recalled by changing a label.

## 6. When a member leaves

**POLICY DECISION (not enforced by code)**

- Verify the request and reconcile the member’s balance, deposits, loans and unresolved disputes privately. Give the member an approved final statement. Preserve outstanding entries for grouped reporting without publishing a one-person total.
- End routine member access when authorized. Follow the SACCO’s reviewed retention rules for local records. Do not promise that old encrypted blockchain records or copies held by others can be erased.
- A member who never held group secrets does not normally trigger group rotation. If the member was also a custodian or had access to a secret, follow the relevant departure procedure.

## Evidence for the technical reviewer

All paths below refer to [LEZ at the pinned revision](https://github.com/logos-blockchain/logos-execution-zone/tree/1a003bfbfb89fcf987f62975cd08a401169e1b8c) (`scaffold.toml:4–6`). K means `lee/key_protocol/src/key_management`. W means `lez/wallet/src`. These are source findings. No live key ceremony, recovery or rotation was performed.

- **A. Creation and wrapping.** `K/group_key_holder.rs:40–60,76–88,125–164,166–178,201–234`. A random secret is sealed per recipient. Raw distribution is unsafe. The source requires encryption at rest.
- **B. Storage and recovery.** `W/lib.rs:255–264`, `W/storage/key_chain.rs:118–127,728–736,794–796`, `W/storage/persistent.rs:18–35`, `W/storage.rs:76–96,157–163`. The save path serializes the key data. The inspected mnemonic restore builds new key trees. Also review the logging paths in `W/lib.rs:1070–1079` and `lee/state_machine/core/src/encryption/mod.rs:203–214`.
- **C. Joining.** `W/cli/group.rs:53–68,94–143,146–172`. Group creation, invitation, joining and generation of a dedicated sealing key are present. The lower-level insert can replace an existing label (`W/storage/key_chain.rs:686–692`).
- **D. Account identity.** `W/lib.rs:493–516`, `W/storage/key_chain.rs:342–352`, `K/group_key_holder.rs:134–164`. The wallet derives account keys from group and account details.
- **E. Read access.** `K/secret_holders.rs:22–43,89–118`, `W/lib.rs:1040–1082,1117–1127`, `W/storage/key_chain.rs:421–451`. See [the design review](https://github.com/LOGOS-UGANDA/transparent-sacco/blob/de2fafeb7b973d7dfd36e3e58dd8213a18c96002/docs/phase4/design-decisions.md) for the gap between decryption and tracking updates.
- **F. Removal.** `W/cli/group.rs:84–91`, `W/lib.rs:371–377`, `W/storage/key_chain.rs:694–697`. The local removal function changes the local collection.
