# How Transparent SACCO keeps members’ finances private

**Field guide for members, committee officers, supervisors and developers**

[Phase 4, Steps 7–8](roadmap-sacco-pivot.md#phase-4-privacy--steps-78) · [GitHub issue #6](https://github.com/LOGOS-UGANDA/transparent-sacco/issues/6) · [One-page member guide](privacy-for-members.md) · [Test and demonstration guide](phase4-acceptance.md)

## The explanation to give at a meeting

Amina deposits UGX 100,000 by mobile money. The provider moves the money. The treasurer records what happened in the SACCO ledger. Amina can check her receipt and confirm it. An authorized supervisor can investigate a complaint without getting permission to change the books. Other members can check the SACCO’s published totals without being handed Amina’s payment reference or balance.

**Why can the public figure lag behind Amina’s receipt?** Suppose public savings jump from UGX 8,000,000 to UGX 8,100,000 just after people see Amina leave the office. Anyone who knows that hers was the only payment can work out the amount. Encrypting her account alone would still leave that clue. The SACCO therefore reviews payments in groups before publishing a change.

This is a **local pilot**. The team exercised real program logic on a local Logos Execution Zone network with fictional accounts and development proofs. No funds moved. The pilot does not establish that a bank received a payment, provide a production login service or certify the packaged Basecamp app for real members.

## 1. Follow the money and the record separately

| Event | Who acts | What the ledger records | What to check |
| --- | --- | --- | --- |
| Join | Authorized officer | A private member record linked to an identity and the SACCO’s membership register | The identity belongs to the right member and is not enrolled twice. |
| Save or buy shares | Treasurer | A private receipt, the correct balance change and an entry in the authorized register | Match the provider, destination, reference, amount and category to the original evidence. |
| Confirm | Member | Confirmation against the particular receipt reviewed | Checking a receipt must never credit the balance again. |
| Request a loan | Member | A private application and its link to the member | Check the amount, purpose and approval requirement. |
| Vote | Eligible officers | Their decisions on the reviewed version of the loan | A second click by one officer cannot replace another officer’s vote. |
| Pay out | Treasurer after approval | Evidence of an off-chain disbursement and its private receipt | Approval alone does not establish that money was paid out. |
| Repay | Treasurer | A repayment receipt and the revised loan record | A repeated reference or an amount beyond the remaining principal needs investigation. |
| Report | Preparer and independent reviewer | Eligible grouped changes and public totals | Compare against provider statements and check what an outsider could infer. |

In the [signed workflow](../programs/sacco_ledger/client/examples/private_receipt/flow.rs), a fictional member confirmed a UGX 100,000 deposit. An officer rejected one UGX 200,000 loan. The member made a **separate application**. Two officers approved it. The treasurer recorded the payout and a UGX 200,000 repayment. The wallet checked that the second loan was fully repaid. These events exercise the rules for recording activity outside the app.

**If a receipt looks wrong**, do not confirm it or submit the payment again. Keep the original provider receipt and contact the treasurer privately. Escalate an unresolved difference to the Supervisory Committee. Never put a payment reference, telephone number or private screenshot into a public issue or expense description.

## Officer accounts and private membership

One person can have a private member identity and a separate public officer account. During enrollment the administrator must verify both against the officer register. The last field in the private enrollment payload is the public officer account, or an explicit declaration that the member holds no office. The fictional demo creates ordinary members. The ledger cannot discover an undisclosed account belonging to the same person.

The private member record blocks that officer from recording their own deposit. A loan application must repeat the registered link exactly. The loan keeps a private copy for voting and disbursement checks. This does not publish the association in the SACCO totals. Use one verified officer account per person for this pilot. Stop affected operations if roles or keys change. Reconcile existing records and open loans before resuming. The pilot has no automatic relinking or legacy migration.

The private Borsh layouts changed. Rebuild clients and the guest together and start with fresh fictional records. Do not interpret missing fields on old records as a declaration that the member has no officer role.

## 2. Who can see or change what?

| Reader | Intended access | Boundary |
| --- | --- | --- |
| Member | Their own authorized balance or receipt | Knowing somebody’s membership number or selecting a tab gives no permission. |
| Treasurer and committee | Details required for their assigned work, including review and voting | A recording role does not automatically qualify someone to independently review the same entries. |
| Supervisory Committee | A limited view of one approved record | Viewing does not grant power to vote, disburse or record repayments. |
| Public | Released savings, shares, loan payouts and repayments, plus public expenses and summaries | An unreleased change is absent from the public figure. Zero published growth does not prove zero activity. |

The wallet can return just the relevant fields. A balance view contains savings and shares. A receipt view contains category, amount and confirmation status. A loan view contains principal, amount repaid and status. A disbursement or repayment view contains the corresponding amount. The interface must never display the raw wallet response, keys or a payment reference in a general status box.

**Privacy has limits.** Public accounts, timing, spending descriptions and the size of encrypted data can provide clues. Someone who knows four of five amounts might calculate the fifth. A signed review must consider outside knowledge as well as the numbers. An authorized reader can also copy what they see. Clearing the screen reduces accidental exposure.

See the [auditor controls](../programs/sacco_ledger/client/auditor.md), [member identity check](../programs/sacco_ledger/client/src/private_bridge/local_host/member.rs) and [display rules](../modules/sacco_ui/qml/WalletRequest.qml).

## 3. How the SACCO publishes totals

The team chose private individual amounts with grouped public totals. Publishing every change immediately would make totals fresher but easier to trace. Keeping everything private would make public oversight harder. Grouping trades some speed for a public figure that is less revealing.

### A worked example

This fictional table is for a **private review**. The figures differ from the equal deposits used in the live demonstration.

| Savings receipt | Member | Amount in UGX |
| --- | --- | ---: |
| 41 | A | 500,000 |
| 42 | B | 300,000 |
| 43 | C | 700,000 |
| 44 | D | 200,000 |
| 45 | E | 300,000 |
| **Group** | **Five distinct members** | **2,000,000** |

The largest contribution is 700,000 divided by 2,000,000, or **35%**. The group passes the pilot’s two numerical checks. It has at least five different members and nobody contributes more than 40% of the increase. Five payments from one person count as one contributor. Officers combine that person’s receipts before checking the percentage.

If the remaining checks pass, the public can see savings rose by UGX 2,000,000, bringing the reported total from UGX 8,000,000 to UGX 10,000,000. The private receipt list stays inside the review.

### What officers do at each reporting checkpoint

1. **Reconcile.** Compare the authorized register to provider statements. Account for every eligible receipt since the last published position. A preparer and a different authorized reviewer check the evidence. The reviewer must be independent of the recording of included entries.
2. **Check disclosure.** Consider timing, known amounts, overlapping reports and related categories. Publishing UGX 2,100,000 overall beside UGX 2,000,000 in savings would expose UGX 100,000 in held shares. Withhold the revealing combination.
3. **Freeze.** Agree where this group ends. The ledger saves that cutoff and a fingerprint of the approved review privately. Public balances stay unchanged. Receipt 46, arriving afterwards, belongs to a later review.
4. **Settle.** Publish the eligible group, update the public figures and move the private reporting position together. This is called an *atomic update*. If one part fails, none of the changes should take effect. Here settlement means publishing accounting results. It does not move money.
5. **Check the result.** Read back the confirmed state. A pending response means the outcome is still unknown. A period summary copies the published figures at that point. It cannot fill gaps in private records.

Savings and share capital can qualify separately. Review loan payouts and repayments together at the same cutoff. If either side is unsafe, hold both. Carry a held group forward intact. After two consecutive held checkpoints, privately alert the chair under the pilot policy. Escalation does not remove the privacy checks.

### Why the loan figures travel together

Suppose reported payouts increase by UGX 500,000 and repayments by UGX 100,000. Reported outstanding principal increases by UGX 400,000. Publishing only one side could mislead readers or expose a small payment through subtraction. In the [paired loan simulation](../programs/sacco_ledger/client/tests/savings_approvals/capital/loans.rs), quiet periods, late arrivals, too few repayments and a deliberate privacy hold delayed publication. Two qualifying groups eventually produced UGX 1,000,000 paid out and UGX 200,000 repaid. The reported principal still outstanding was **UGX 800,000**. This calculation does not estimate interest or cash in the bank.

Read the [grouped reporting policy](../programs/sacco_ledger/grouped-public-totals.md) for the precise rules, delayed publication and corrections.

## 4. What stops missing and repeated payments?

| Situation | Expected response |
| --- | --- |
| The same submission arrives twice | The same request identifier and identical contents identify a replay. Look up the existing receipt. |
| An identifier is reused with a different amount | Reject the conflicting request. |
| Someone changes the request identifier and submits the same provider payment again | Compare the provider, destination and payment reference. Also check for a reused receipt address. |
| A reviewer leaves receipt 43 out of an existing history | Recalculate the ordered history and compare it with the authorized register. Stop on a mismatch. |
| Someone starts a second book to bypass the checks | The SACCO has a binding to its authorized register. The program checks the binding when it processes the private records. |
| A payment appears on a bank statement but never reached the ledger | The program cannot discover it from ledger history alone. A person must reconcile the original statement and investigate. |
| A reply vanishes after submission | Recover the saved request and check the chain, private position and existing report before considering another submission. |

A **checkpoint** is a saved reference to the last reviewed position. It helps the wallet determine where to resume. An older backup can omit a recently accepted payment. A backup with the same total can even contain different receipts. Check the ordered history and the latest authoritative state before continuing. If they disagree, stop publication and reconcile privately.

The [register code](../programs/sacco_ledger/core/src/transition/register.rs) checks receipts. The [reporting code](../programs/sacco_ledger/src/reporting.rs) applies publication rules. The [recovery demonstration](../programs/sacco_ledger/client/examples/private_receipt/grouped.rs) deliberately loses a settlement response and checks that no second report appears.

## 5. Where Logos fits

A member sees a button. Several pieces of software have to agree before anything changes. The [architecture](architecture.md) explains the wider project. The older React and Hardhat prototype is historical. The privacy pilot uses Rust and the Logos Execution Zone.

| Component | Plain English | Where to look |
| --- | --- | --- |
| Basecamp, the standalone shell and Qt Quick (QML) | The desktop host and the screens members and officers use. A packaged Logos module has an `.lgx` extension. | [Screen entry point](../modules/sacco_ui/qml/Main.qml) |
| `sacco_core` | The C++ module behind those screens. It checks requests and connects the app to the ledger and wallet. IPC means a request between processes. FFI is the boundary between languages such as C++ and Rust. | [Core module](../modules/sacco_core/src/sacco_core_impl.cpp) |
| IDL and Borsh | The interface definition lists the program’s operations and fields. Borsh converts structured values to bytes in an agreed order. Encoding by itself does not hide a value. | [IDL artifact](../artifacts/sacco_ledger-idl.json) |
| `lez_core` and the indexer | The wallet interacts with accounts. The indexer helps find transactions and blocks. Seeing an indexed transaction does not give permission to open a private record. | [Pinned module dependencies](../modules/sacco_core/flake.nix) |
| LEZ and LEE | The Logos Execution Zone processes transactions. Its execution engine runs the SACCO rules. The sequencer orders submitted transactions into blocks. A wallet must synchronize before trusting its local copy. | [Local network launcher](../scripts/private-localnet.sh) |
| `sacco_ledger` | The Rust program decides which accounts an instruction needs and what may change. Its plan identifies the effects and the apply step checks the change to each record. | [Plan](../programs/sacco_ledger/src/plan.rs) and [apply](../programs/sacco_ledger/src/apply.rs) |
| RISC Zero and the guest program | The guest is compiled for the RISC-V instruction set. A zero-knowledge virtual machine can prove execution while keeping private inputs out of the public result. Development mode exercises the code without producing production-secure proofs. | [Build dependencies](../programs/Cargo.toml) |
| Nix, CMake, Cargo and Logos tooling | Nix pins build inputs, CMake builds native components and Cargo builds Rust. Logos tooling helps deploy the program and run the app. Deployment and the member app are separate checks. | [Deployment](deploy.md) and [testing](testing.md) |

### What a private transaction contains

A **shard** is the part of an account used by a particular program. The wallet works with the private state needed for a request. The ledger checks the permitted change. A **mixed transaction** can update a private receipt and a public authorization or report in one operation. Its public effects still need careful design.

- A **note** carries encrypted information about a private record. A reader needs the appropriate key and the correct note.
- A **commitment** is a fingerprint that binds the hidden state to an account. The wallet checks it against the expected record.
- A **nullifier** identifies a previously used private state so that state cannot be spent or updated again as though it were current. Duplicate bank references need their own register checks.
- A **witness** supplies private information required to check a transition. Keep witnesses, private instruction bytes and decrypted records out of public JSON, logs and screenshots.
- A **signature** shows that a key authorized a particular message. It cannot establish that the bank transfer happened or that two signing keys belong to independent people.

### Why record size matters

Even when observers cannot read a record, a longer encrypted message can tell them something changed. Padding fills a short message to a standard size. A [Phase 4 measurement](https://github.com/LOGOS-UGANDA/transparent-sacco/blob/de2fafeb7b973d7dfd36e3e58dd8213a18c96002/docs/phase4/design-decisions.md) compared serialized member records under the earlier layout, before officer links.

| Loan identifiers in one member record | Record bytes | Encrypted bytes after padding |
| ---: | ---: | ---: |
| 0 | 100 | 512 |
| 8 | 356 | 512 |
| 9 | 388 | 541 |
| 128 | 4,196 | 4,349 |

These are size experiments, not a promise that the pilot accepts all four records. The [member transition](../programs/sacco_ledger/core/src/transition/member.rs) checks the [359-byte budget](../programs/sacco_ledger/core/src/transition/register.rs). The new field adds one byte for ordinary members and 33 bytes for linked officers. Eight loan IDs now take 357 bytes for an ordinary member. Seven take 357 for an officer. An additional ID in either case exceeds the budget. A rejected application must not be retried publicly to bypass that limit. Longer purposes, references, votes and evidence identifiers also consume space. The grouped reporting pilot separately limits the combined historical payment entries to 128. A larger deployment needs a reviewed way to carry history forward.

## 6. How login and one-time access work

1. A trusted operator establishes who may use each role and which signing key belongs to them. Choosing **Member** or **Auditor** on screen cannot do this.
2. The wallet creates a fresh challenge tied to the role and exact request. In the interactive pilot the signer uses an enrolled public key and an SSH agent. The automatic test uses disposable keys. A signature copied from another challenge should fail.
3. The host checks the member identity or current supervisory authority. It checks the program, SACCO, selected record and current ledger state. Starting the screen before taking the checkpoint reduces the risk of the chain advancing while the screen loads.
4. In the connected pilot the host sends a short-lived permission through a private process connection. The member does not type it. One operation consumes the permission. The host checks the scope again before releasing a result.
5. The app displays the approved fields. **Clear**, changing tabs or the screen timer removes the displayed result. If access is denied, start a fresh authorized request. Never send keys to a colleague for troubleshooting.

The [login prompt](../modules/sacco_ui/pilot.py), [single-request bridge](../modules/sacco_ui/session.py) and [wallet host](../programs/sacco_ledger/client/src/private_bridge/local_host.rs) show the boundaries. The special Qt launcher exercises the screens and native wallet methods. Ordinary packaged Basecamp private writes are still blocked. The pilot does not automatically enroll a real member or establish separate custody on independent devices.

## 7. Who holds the keys when people change roles?

The following explains key responsibilities and proposed operating procedures. The local test does not certify a complete custody or disaster recovery service.

| Term | What it means for the SACCO |
| --- | --- |
| Group Master Secret (GMS) | Sensitive starting material for deriving group account keys. Restrict it to approved custodians. It gives much broader access than a single-record inspection. |
| Viewing public key (VPK) and viewing secret key (VSK) | The public part helps encrypt for an intended recipient. The matching secret helps open records. A viewing secret may reveal more than one receipt. |
| Authorization secret key (ASK) | Sensitive material used to authorize private account operations. A supervisor should not receive it to inspect a receipt. |
| Nullifier secret key (NSK) | Helps the wallet mark prior private states as consumed during an update. Keep it inside the trusted wallet. |
| Sealing key | A custodian uses their secret key to open an invitation encrypted for them. Each custodian needs their own protected delivery. |

**Treat wallet files as sensitive.** Local storage can contain secret material and cached records. Protect the device, restrict file access and encrypt backups. Keep wallet storage, recovery copies, private register histories and signing material out of Git. Test restoration with disposable records before relying on it.

**When a treasurer leaves**, suspend the old access, pause affected updates and inventory unsettled receipts. Preserve the last confirmed public report and private position. Replace credentials and rotate affected shared secrets under independent oversight. Reconcile the old and new records before resuming. Removing a name from a role list cannot erase a copy of a secret already taken.

**When a device is lost**, revoke the affected session and investigate possible copying. An approved remaining custodian may be able to issue a new invitation. If only a protected recovery copy survives, follow controlled restoration and reconcile before recording new activity. If every working secret and recovery copy is lost, encrypted history may be unrecoverable. Independent statements may help reconstruct facts without recovering the original encrypted data.

See the [custody and recovery design](phase4/gms-key-lifecycle.md) for the earlier design work. A member exit, succession or beneficiary decision still requires an approved SACCO process.

## 8. What was tested and what the results mean

| Check | Result | Limit |
| --- | --- | --- |
| Member and supervisor screens | The live local wallet returned the correct balance and receipt. The supervisor saw a savings receipt for UGX 100,000 marked unconfirmed. Wrong identity, signer, role and revoked access were denied. | Fictional identities and offscreen Qt interactions. |
| Committee screen | Five deposits of UGX 100,000 produced no public increase at freeze. After a lost settlement reply, the wallet recovered one UGX 500,000 report and refused a duplicate. | This live network scenario covered savings. |
| Compiled ledger | In the [four-category test](../programs/sacco_ledger/client/tests/savings_approvals/capital.rs#L604-L619), savings, share capital and payouts each grew by UGX 500,000. Repayments grew by UGX 100,000. Existing expenses remained UGX 77. | A ledger integration test with separate fictional data. |
| Regression checks | 223 Rust tests passed by default after the officer-link update. Eight more passed with the required fixtures, bridge or development prover. The checked-in IDL matched and Clippy passed with warnings treated as errors. | 231 distinct Rust tests. Separate login and Qt checks are outside that count. |

For a demonstration, follow [the acceptance guide](phase4-acceptance.md). Use the [one-page explanation](privacy-for-members.md) with members. For engineering review, begin with [the wallet design](../modules/sacco_core/privacy/wallet-and-auditor-design.md) and the [private wallet setup](../modules/sacco_core/privacy/local-wallet-host.md).

**Before real deployment**, verify the packaged application, independent signers, protected key storage, lost-device recovery, existing-record migration, capacity and production proofs. A mobile performance claim requires measurements from a real device. Storing evidence externally and sending notifications belong to later roadmap work. Never demonstrate with a real member’s identity or financial details.
