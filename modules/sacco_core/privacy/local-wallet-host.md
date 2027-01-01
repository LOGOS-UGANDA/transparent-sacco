# Running the private wallet connection check

Phase 4G-D2 uses a fresh Linux test network and an unfunded test wallet.
The sequencer is the local LOGOS service that orders transactions into
blocks. The wallet asks it for the current block and checks its own
progress against that height. A separate private connection carries
wallet requests on the same machine.

## What the team can see

The [launcher](../../../scripts/private-localnet.sh) starts a standalone
sequencer, checks its health, runs the [wallet host example](../../../programs/sacco_ledger/client/examples/local_wallet_host.rs)
and stops the sequencer. On success the terminal shows the local block
height and confirms the private socket check. A new ledger can be at
block zero. A connection says nothing about the balance of a real member.

The [host](../../../programs/sacco_ledger/client/src/private_bridge/local_host.rs)
creates a new private account and checks that the wallet can find it.
The check accepts a one-time health permission, refuses a replay and
refuses a record read using a different health permission. No SACCO,
member or supervisory permission is created by the launcher. No funds
move. A standalone node uses a simulated underlying chain. Development
proofs are unsuitable for production.

## Run locally

Use a Linux build directory under the Ubuntu user's home. Check both
the Ubuntu filesystem and the Windows drive holding the Ubuntu virtual
disk. Space reported inside the virtual disk can exceed physical space.
Build only with adequate room for Cargo and native dependencies.

Use LOGOS Execution Zone v0.3.1 at commit
`1a003bfbfb89fcf987f62975cd08a401169e1b8c`. Set LEZ_SOURCE to the
absolute path of that clean source tree. The standalone feature is
essential. The regular sequencer expects a separate Bedrock service.
Use the existing LEZ build environment described in the
[deployment notes](../../../docs/deploy.md#L32-L46).

From the SACCO repository root, after setting LEZ_SOURCE and
CARGO_TARGET_DIR, run these commands.

```bash
cargo +1.98.1 build --locked --manifest-path "$LEZ_SOURCE/Cargo.toml" \
  -p sequencer_service --features standalone --bin sequencer_service
cargo +1.98.1 build --locked --manifest-path programs/Cargo.toml \
  -p sacco_ledger_local_client --example local_wallet_host
bash scripts/private-localnet.sh
```

The full upstream workspace can require extra integration-test dependencies
even for a sequencer-only build. For the local pilot a temporary archive of
the pinned commit excluded the unrelated integration_tests workspace member.
The SACCO workspace and upstream checkout did not need a dependency change.

Ports 3040 and 9000 must be free. The launcher binds both to loopback,
disables peer discovery, uses a 1 MiB block limit and starts with an empty
list of funded accounts. It preserves each run under the Linux build
directory. Keep that directory private. Never import real keys or reuse
this wallet for funds. A missing service, stale wallet or occupied port
must stop the check.

## Boundary for an approved inspection

Only a trusted process may call Host::inspect. It must supply a current
grant from independent finalized history, a private delivery channel for
the one-time reference, an identity signer that checks the requested
scope, and a way to refresh the grant after signing. The wallet checks
the grant before handing out a reference and rechecks at completion.
The app never chooses the trusted checkpoint or receives the wallet key.
See the [wallet contract](README.md#local-app-and-wallet-connection-4g-d1).

## Private receipt demonstration (4G-D3)

In Ubuntu use the build environment above. Set SACCO_GUEST_ELF to the
compiled SACCO guest binary and JSON_HPP to the nlohmann single header.

```bash
cargo +1.98.1 build --locked --manifest-path programs/Cargo.toml \
  -p sacco_ledger_local_client --example private_receipt
bash scripts/private-localnet.sh --deposit
```

This mode gives one disposable fee payer valueless test units at genesis.
It deploys the ledger, registers a fictional SACCO and enrolls a member.
The member starts at zero and receives a savings receipt for UGX 100,000.
The private balance increases. The public total stays at zero until a
separate grouped report qualifies. The SACCO, recorder and binding address
are visible. The wallet pads the three private updates to seven entries.

The C++ inspection method runs with a test module context. The supervisor
sees Savings, UGX 100,000 and unconfirmed. The wrong signer and a grant
withdrawn during signing both get “Record unavailable”. The pilot supplies
fictional signer keys and pins the just-recorded receipt at the current
local block. This does not test a production grant service or the full UI.
A durable reservation and reconciliation store is also required before
enabling report submissions. This setup leaves these permissions closed.

## Five-member group and a lost reply (4G-D4)

Use the same environment and rebuild the private_receipt example above.
Run `bash scripts/private-localnet.sh --grouped` from the repository root.
The launcher creates a separate network every time.

1. Five fictional members save UGX 100,000 each. The private wallet checks
   each receipt and balance. Public savings remain zero.
2. Two different test keys approve the group. Freezing fixes which payments
   count. It publishes no savings increase.
3. A separate pair of signatures approves settlement. The pilot saves the
   request before submission and discards the app's response.
4. The pilot reopens the wallet, reads the saved request and checks the
   private register, SACCO totals and exact public report against the
   expected result. Report 1 shows an increase and closing total of UGX
   500,000. A retry cannot reserve the same settlement twice. Report 2
   remains empty.

The public can see the aggregate, reporting metadata and public accounts.
People who already know other contributions might infer an individual
amount. The pilot uses fictional reconciliation evidence and one wallet
controls both keys. It does not establish separate human custody.

The [recovery test](../../../programs/sacco_ledger/client/examples/private_receipt/grouped.rs)
reserves one freeze and one settlement per fresh pilot directory. It keeps
the expected result in memory while reopening wallet storage. It tests a
lost app response after submission, not process crash recovery, an interrupted
pre-broadcast reservation or repeated monthly operation. Keep the saved
requests private. They include the individual payment history.

## Member access pilot (4I-A)

Run the existing --deposit check on a fresh local network. The C++ pilot
reads the fictional member's balance and UGX 100000 receipt separately.
It rejects a wrong signer, revoked login, different identity and supervisor
route. Public savings stay at zero until reporting. No funds move.

The trusted host chooses the program, SACCO, member, current note and block.
The resolver must authenticate the current user independently and check
enrollment for this SACCO and member. Never authorize by account lookup alone.
Bind the private identity to a verified signing key and fresh session. Rotate
the session on logout, revocation, key change or scope change. The signer
must approve only the selected read. Each reference lasts at most 60 seconds.
Keep it private and out of URLs, logs and command lines.

In a connected app choose Member, enter a fresh member reference and choose
View record. Clear hides the result. The pilot delivers references to a test
process via stdin. The offscreen UI test uses a simulated bridge. The [Qt pilot](../../../docs/phase4-acceptance.md) adds automatic delivery for local sessions. Production enrollment remains separate. Never use these
fictional keys or development proofs for real members.
