# Phase 4 privacy acceptance audit

This audit covers [Issue 6](https://github.com/LOGOS-UGANDA/transparent-sacco/issues/6).
The team tested the Qt screens offscreen with disposable accounts on a
standalone LOGOS Execution Zone network. The tests use development proofs.
No real money moves.

| Requirement | Evidence in this worktree | Conclusion |
| --- | --- | --- |
| Private balances and loans | programs/sacco_ledger/client/examples/private_receipt.rs and private_receipt/flow.rs. Qt requests enrolled a member, recorded and confirmed UGX 100000, rejected a loan, approved a separate loan twice and verified UGX 200000 fully repaid. | Local workflow demonstrated. The ordinary Basecamp write methods remain blocked. |
| Supervisor can view private records | The Member screen displayed the correct balance and receipt. The Auditor screen displayed savings, UGX 100,000 and the unconfirmed status. The wallet denied the wrong signer, wrong member, revoked access and a member reference used for supervision. | Passed with automatic permission delivery through the local Qt bridge. |
| Public SACCO, loan and expense totals | The Committee screen published a savings group once. The compiled ledger test [main_ledger_grouped_settlement](../programs/sacco_ledger/client/tests/savings_approvals/capital.rs#L604-L619) checked all four categories and preserved the expense total. | Passed for savings on the local network and for all four categories in the ledger test. |
| One-page explanation | [Member guide](privacy-for-members.md) | Included. |

## Outstanding acceptance evidence

The table records the earlier local pilot run. Review [the single-wallet proposal](https://github.com/LOGOS-UGANDA/transparent-sacco/issues/6#issuecomment-8254423495) before treating this as an agreed milestone. The [Option C guide](phase4/gms-key-lifecycle.md) describes planned handover and recovery. Shared custodian accounts, an independent supervisor viewing key and live packaged wallet support remain open.

**Android proving time remains unmeasured.** On a physical Android phone, use an on-device production prover with development mode and remote proving disabled. Use only a fictional private deposit. Record the phone model, Android version, app revision, guest image and prover version. Time the actual local proving call with a monotonic clock, excluding setup, network submission and receipt verification. Verify the resulting proof separately. Report the first run and three repeat timings, any failures and whether the device throttled. If the phone only submits to a desktop prover, record that limitation and leave the measurement open.

## Local Qt pilot

### Test coverage

The Rust workspace passed 219 tests in the default run. Each of the eight
tests that requires extra setup passed separately, giving 227 distinct tests.
Those eight cover the native bridge, private deposit and loan lifecycle,
wallet fixtures, grouped savings, shares, paired loans, four-category
settlement and settlement on the compiled main ledger. The IDL check
confirmed the checked-in artifact is current. Clippy passed with warnings
treated as errors. Qt and agent checks are separate from the Rust count.

### Running the screens

Use the build prerequisites in [the wallet guide](../modules/sacco_core/privacy/local-wallet-host.md).
Use Linux, OpenSSH, Python with PySide6 Essentials and a fresh test wallet only.
Rebuild the private_receipt example after changes. Run from the repository root.
Keep the launcher, role enrollment directory and wallet under the trusted operator's control.

For interactive review set SACCO_UI_PILOT=1 and leave SACCO_AUTO_TEST unset.
Set SACCO_ENROLLED_KEYS to an absolute directory of trusted Ed25519 public keys
named Admin.pub, Treasurer.pub, Member.pub, OfficerA.pub, OfficerB.pub and
Supervisor.pub. Use distinct test signers with agent confirmation enabled.
The launcher must establish the correct identity for each role. The local
demo uses one wallet and either one member or five for grouped savings. It does not provision real
SACCO members, establish independent devices or support a production login.

Run bash scripts/private-localnet.sh --deposit. Check the role, action and
amount on each wallet prompt. Cancel stops the flow. Sign in and authorize
once to proceed. A signature covers one challenge and the prepared operation.
These actions use a fixed fixture. The host constructs the transaction.
The screen does not accept arbitrary payment instructions.

Set SACCO_UI_READS=1 for the separate read run. Use --deposit for Member
and Auditor or --grouped for Committee. Click View record or Submit on the
selected tab. The host delivers the permission over a private pipe. Never
paste keys or account references into a public form. Pending requires checking
the wallet before any retry. The test bridge wraps the native socket methods
and does not load the packaged Basecamp application.

For unattended tests only, use QT_QPA_PLATFORM=offscreen, QT_QUICK_BACKEND=software
and SACCO_AUTO_TEST=1. This generates disposable keys and clicks fictional
approvals. Never use unattended mode with real records. To test agent login
separately, use SACCO_TEST_AGENT=isolated ssh-agent python3 modules/sacco_ui/tests/login.py.

## What the team can demonstrate

1. Open **Member** and choose **View record**. The host prepares the screen
   before checking the latest block. The member sees one balance or receipt
   without typing a permission code.
2. Open **Auditor** and choose **View record**. An authorized supervisor can
   check a receipt. This screen has no controls to approve or change it.
3. In **Committee**, submit **Freeze** and then **Settle** when the wallet
   requests each action. In the live test, five UGX 100,000 deposits left the
   public figure unchanged at freeze. After settlement the test discarded the
   response, reopened the wallet and recovered one UGX 500,000 report. The
   wallet refused the duplicate before broadcast. No second report appeared.

The four-category test used fictional figures. Savings, shares and loans
paid out increased by UGX 500,000 each. Repayments increased by UGX 100,000.
Expenses stayed at UGX 77. The test then advanced through a quiet period and
checked that none of the four report numbers changed.

The launcher opens a separate window for each request. The automated pilot
uses fictional signers. Separate agent tests check the enrolled public key.
These checks do not establish independent custody of production keys or
certify a packaged Basecamp release.
