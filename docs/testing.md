# Testing Transparent SACCO

What you can verify today, and how Basecamp fits in.

## Reality check

| Layer | Testable now? | What “working” means |
|-------|---------------|----------------------|
| Legacy UX prototype (`prototype/`) | Yes, as a demo only | Old Hardhat fee-custody flows; does not test the current SACCO ledger |
| LEZ program (host handlers) | Yes | `RISC0_DEV_MODE=1 cargo test --workspace` in `programs/` passes; CI runs it with clippy and the IDL drift check |
| LEZ program on-chain | Yes, on a local sequencer | Guest built, deployed with `logos-scaffold`, and `Initialize` verified; see [deploy.md](./deploy.md) |
| `sacco_core` / `sacco_ui` in Basecamp | Yes, local `.lgx` | `lgs basecamp build --variant lgx` and `lgs basecamp install` build and install the modules declared in `scaffold.toml` |
| SACCO ledger flow | Yes, the Phase 3 demo flow | In Basecamp: record a deposit, the member sees and confirms it, an expense passes multi-sig and is executed; captured in [screenshots/issue-5/](./screenshots/issue-5/) |
| Private member accounts | Not yet | Phase 4 ([issue #6](https://github.com/LOGOS-UGANDA/transparent-sacco/issues/6)) |
| Published install from a package repository | Not yet | Phase 6 ([issue #8](https://github.com/LOGOS-UGANDA/transparent-sacco/issues/8)) |

Basecamp is where the product UI and modules are exercised, and it is also useful for learning the stack (wallet, LEZ, Package Manager).

---

## A. Use Basecamp now (stack rehearsal)

1. Install from [logos.co/basecamp](https://logos.co/basecamp).
2. Open Basecamp and confirm bundled modules load (Package Manager / Modules).
3. Optionally create an **LEZ wallet account** to learn how accounts and signing work. Token transfers and custom-token exercises are generic LEZ features, not Transparent SACCO flows: this project records off-chain deposits, loans and expenses and does not hold or transfer SACCO funds.
4. Open the **LEZ explorer / blockchain dashboard** if present — this is the environment `sacco_ledger` will target.
5. Optionally try a third-party module from a community repo:
   **Settings → Package Repositories → Add** a URL from the [forum thread](https://forum.logos.co/t/basecamp-module-repository-links/1843), then install from Applications.

This does **not** test Transparent SACCO itself; it proves your Basecamp + LEZ environment works.

---

## B. Explore the legacy web prototype

This React + Hardhat demo predates the SACCO attestation model. It simulates fee custody and transfers and is not the current product flow or a test of `sacco_ledger`.

```bash
cd prototype
npm install
npm run dev
```

Walk through Dashboard → Institutions → Pay Fees → Verify → Releases to inspect the historical demo only.

---

## C. Test the LEZ program (CLI / host)

Requires Rust + Logos LEZ dependencies (see [lez-programs](https://github.com/logos-blockchain/lez-programs)).

```bash
cd programs
RISC0_DEV_MODE=1 cargo test -p sacco_ledger_program
```

The program can be built and deployed using the steps in [`sacco_ledger/README.md`](../programs/sacco_ledger/README.md) and [deploy.md](./deploy.md). The repository's local Rust client (`programs/sacco_ledger/client`) submits IDL instructions and reads account shards; see [`modules/sacco_core/API.md`](../modules/sacco_core/API.md). These calls record and approve off-chain SACCO activity; they do not deposit or transfer SACCO funds.

Use the local sequencer for development. The current local workflow needs no public testnet wallet or test tokens. Public testnet deployment is deferred, is not needed to build the product, and is not part of the current test steps. See [architecture.md](./architecture.md), the [superseded custody proposal](./custody.md), and [idl.md](./idl.md).

---

## D. Test modules outside Basecamp (recommended first)

### UI preview (standalone)

```bash
cd modules/sacco_ui
nix run    # logos-standalone-app preview
```

Expect: the ledger-context form and the Member, Committee and Auditor tabs. Core calls fail unless `sacco_core` and its `lez_core` and `lez_indexer_module` dependencies are installed alongside; the Basecamp path in section E installs them together.

### Core via `logosctl`

```bash
cd modules/sacco_core
nix build .#lgx-portable
logosctl daemon start --detach
logosctl package install --file ./result/*.lgx --yes
logosctl module load sacco_core
logosctl call sacco_core getStatus
logosctl daemon stop
```

Use `getStatus` to verify module loading. Ledger methods need a configured wallet and ledger context (`setLedgerContext`) and the `lez_core` dependency; see [`modules/sacco_core/API.md`](../modules/sacco_core/API.md).

Official walkthrough: [Build and run a Logos core module](https://docs.logos.co/core/build-modules/build-and-run-a-logos-core-module).

---

### Storage retrieval verification

From the repository root, run the offline suite with Python 3.11 or later:

```bash
python3 -B -m unittest discover -s scripts/storage/tests -v
```

The suite uses simulated CLI and node responses. It checks retrieval integrity,
event correlation, deadline and cancellation classification, and the conditions
each topology must satisfy. It does not start LOGOS or establish live
compatibility. The Storage GitHub Actions workflow is configured to run this
same command with Python 3.11 and 3.12 when Storage scripts or the workflow
change. Hosted job
results must be checked separately after publication.

#### Prepare the pinned standalone bundle

Use x86-64 Linux or WSL with Python 3.11+, a Linux kernel with PID descriptors
(`pidfd_open` and `pidfd_send_signal`), user network and mount namespaces, and support for mounting a private tmpfs.
The launcher also supports a disk-backed `/tmp`. It was exercised with
persistent ext4 bound to `/tmp` inside a private outer namespace. The recipe uses `curl`, `tar` and `sha256sum`. Live runs also use
`ip`, `ss` and `unshare`. Check space with `df -h /tmp "$HOME"` or substitute
the filesystem where you will keep the lab. Allow at least **1 GiB free** there
and **64 MiB free** on tmpfs for the current synthetic suite. These are working
allowances, not measured minimums. The archive is 110,819,630 bytes, the
extracted bundle and separated downloader use about 357 MiB together, and the
preserved four-case and negative labs used about 2.3 MiB and 68 MiB respectively.

Use the public [LOGOS CLI 0.3.2 release](https://github.com/logos-co/logos-logoscore-cli/releases/tag/0.3.2).
The archive checksum below matches both the
[release API asset digest](https://api.github.com/repos/logos-co/logos-logoscore-cli/releases/tags/0.3.2)
and the preserved archive used to reproduce the bundle. Run this from the
repository root with `BUNDLE_PARENT` set to an existing absolute directory on
the external lab filesystem. The recipe extracts a verified AppImage without
starting LOGOS or installing packages.

```bash
set -eu
umask 077
REPO_ROOT=$PWD
PREP=$(mktemp -d "$BUNDLE_PARENT/logosctl-0.3.2.XXXXXXXX")
(
  cd "$PREP"
  curl --fail --location --show-error --output logosctl-x86_64-linux.tar.gz \
    https://github.com/logos-co/logos-logoscore-cli/releases/download/0.3.2/logosctl-x86_64-linux.tar.gz
  printf '%s  %s\n' 294fbcc6409a8851b7471582bdad2dbfaf681b5d1c67dfffec38ada925dc6762 \
    logosctl-x86_64-linux.tar.gz | sha256sum -c
  test "$(tar -tzf logosctl-x86_64-linux.tar.gz)" = logosctl-x86_64.AppImage
  tar -xOzf logosctl-x86_64-linux.tar.gz logosctl-x86_64.AppImage > logosctl.AppImage
  printf '%s  %s\n' dc2a7e67c7326dada2b9302fb15f9df2cacbe6de3b9db50502ad7831608ffd56 \
    logosctl.AppImage | sha256sum -c
  chmod u+x logosctl.AppImage
  ./logosctl.AppImage --appimage-extract >/dev/null
  mkdir disabled-autoload
  mv squashfs-root/usr/modules-pkg/package_downloader disabled-autoload/
)
APPDIR=$PREP/squashfs-root
cd "$REPO_ROOT"
python3 -B -c 'import sys; from pathlib import Path; from scripts.storage.scenarios import check_bundle; check_bundle(Path(sys.argv[1])); print("Pinned bundle verified")' "$APPDIR"
```

Keep `AppRun`, `usr/bin/` and the bundled Storage files under
`usr/modules-pkg/storage_module/` in the extracted tree. Keep
`disabled-autoload/` alongside `squashfs-root/`. Moving the downloader out
of discovery lets the runner call Storage `start` only after successful
`init`. The runner checks these SHA-256 values before startup:

| File under `APPDIR` | SHA-256 |
|---|---|
| `AppRun` | `56a2e8334c387acbee79e1b609dd1be197bd7a3a051be8ef230c343f57fd1c60` |
| `usr/bin/logos_host` | `ac53f5cfe91e1133b593a9dac6a3e1f54f9cb1753cca04a24f42502aff4ccb3f` |
| `usr/bin/logosctl` | `05b6f91089a561bf258e0345340005e1e0a92d71e1bee8da43e0f63c3f7b6daa` |
| `usr/modules-pkg/storage_module/manifest.json` | `c4597db6821b3dd5f411d4cb1e438a4573c93dc51d9eaeac6f316116441c0902` |
| `usr/modules-pkg/storage_module/storage_module_plugin.so` | `649346533175c0e3aa4876ce8578a0ccf028ced1874d9cbca321123bf0ba5645` |
| `usr/modules-pkg/storage_module/libstorage.so` | `84aee0e7699b1040f872a5a1b3f03dcc536e977743ea5de1610707dc6ce3ca9f` |

**Build provenance.** The verified CLI reports build revision
`96e704df1a8140f069bbf6d5a1cdeab8886c6e41`. At that revision the
[release workflow](https://github.com/logos-co/logos-logoscore-cli/blob/96e704df1a8140f069bbf6d5a1cdeab8886c6e41/.github/workflows/release.yml)
uses `nix build .#ctl-appimage` and wraps the result in the Linux tarball.
The [CLI build lockfile](https://github.com/logos-co/logos-logoscore-cli/blob/96e704df1a8140f069bbf6d5a1cdeab8886c6e41/flake.lock)
pins the Storage module `7548f41ae189917d58c37f0fb6d3a2700b99f59b`
(3.0.2). That input resolves to module builder
`fb8d5513ed2e6ce34d998db59e425d0cbeb985e3` and Storage backend
`56854f4ebce0cfe68e3557d1be21b758ac62ae0c` (0.5.3-56854f4e).
The CLI's AppImage bundler input resolves to
`04a3cf89f8ba3dc20f08a8e2b6c337a672bceda7`.
These are upstream source pins. Verification re-extracted the released bytes;
it did not rebuild them or infer packaged SACCO compatibility. Keep acquired
archives and extracted files outside Git.

#### Run the isolated scenarios

Set `NEW_LAB` to a nonexistent absolute path outside the repository
whose parent already exists. Keep `NEW_LAB` and `APPDIR` on persistent storage
outside `/tmp`: the private mount hides the host's `/tmp` contents.

```bash
python3 -B -m scripts.storage.scenarios --help
SACCO_PARENT_NETNS=$(readlink /proc/self/ns/net) unshare -Urnm sh -ec '
  mount --make-rprivate /
  mount -t tmpfs -o size=64M,mode=1777,nosuid,nodev tmpfs /tmp
  ip link set lo up
  python3 -B -m scripts.storage.scenarios --runtime-dir "$1" --lab-root "$2" --scenario all
' sh "$APPDIR" "$NEW_LAB"
```

Use the launcher command as shown. It creates dedicated network and mount
namespaces, disables mount propagation and mounts a private 64 MiB tmpfs at
`/tmp`. These mounts disappear when the namespace exits; they do not change
the host mounts. If user namespaces or mounts are prohibited by host policy,
stop and report that prerequisite rather than changing host configuration.
The command requires `mount` in addition to the tools listed above.

Use a new lab root for each run. The launcher supplies `SACCO_PARENT_NETNS` from
the parent process before `unshare`. If PID 1's namespace link is inaccessible,
the verifier trusts that launcher-supplied reference. A different namespace
identifier alone establishes neither freshness nor exclusive ownership.
The launcher is responsible for creating and dedicating the namespace.
The runner checks that only loopback is present and both route lists are empty.
`preflight.json` records the observed namespace, reference and its source,
interfaces, addresses, routes, and checked bundle hashes.

Run `online`, `retained`, `cold-offline` or `alternate` instead of `all` to
select one case with a fresh lab root.

| Case | Evidence required |
|---|---|
| `online` | B lacks the CID before the first fetch, A stays online as its only peer, and B verifies the bytes. |
| `retained` | B first fetches with A online. After A stops, B restarts with its same store, no peers, and verifies a local read. |
| `cold-offline` | A is stopped and healthy B has neither content nor peers. Passing the negative case requires a qualifying timeout and a CID-specific missing-manifest diagnostic from that attempt. Availability remains unknown. |
| `alternate` | C obtains and advertises the verified fixture before A stops. Fresh B verifies the bytes while connected only to C. |

Each case generates a deterministic **4 MiB (4,194,304-byte)** fictional file
with varying 64 KiB blocks. Successful retrieval requires a matching completion,
actual length, SHA-256 and byte comparison against the original. All four cases passed on the pinned bundle with this launcher in a controlled
WSL simulation. The outer namespace used a disk-backed ext4 `/tmp`. The
launcher created separate network and mount namespaces and replaced that
view of `/tmp` with its private 64 MiB tmpfs. The host mount record matched
before and after. This run exercised the disk-backed startup path in the
simulation. Running on a stock WSL installation remains to be verified.
The five successful outputs matched the originals in length, SHA-256 and
bytes. The cold-offline case passed its timeout and missing-manifest checks,
and all cases confirmed process and listener cleanup.

Each case prints a JSON verdict and stops the suite on the first failure.
Inspect `evidence.jsonl` and the per-node logs under the external lab root.
Short socket paths and transient LevelDB metadata live in private tmpfs.
The runner snapshots metadata to the external lab after confirming shutdown.
If daemon control is lost, cleanup uses the per-launch process marker,
session and namespace plus Linux PID descriptors to signal matching
survivors. It rechecks process start time before signalling and records the
fallback in `evidence.jsonl`. This assumes cooperative private lab processes
retain the launch markers.
Keep the lab, runtime, keys and logs outside Git. A failure to confirm shutdown
is itself a failed case and leaves the temporary directory for inspection.

For the internal verifier, provide trusted integrity metadata for the exact
stored bytes and a CID from confirmed upload completion. An accepted call is
only dispatch. A matching success event and fresh output must precede a
verified result. Each receiver instance gets one reservation per CID in a
private, exclusively owned session. Recover by confirming termination and
starting a new instance. Even a refused or failed dispatch can leave the CID
reserved; this laboratory policy is not an application retry strategy. Never
clear reservation markers to retry an unsettled transfer.

Expected SHA-256 and byte length must come from trusted upload-side metadata
for the exact stored bytes, bound to the confirmed CID and document version.
Do not derive expected values from downloaded output. Before app integration,
coordinate with the upload owner on where this metadata is held and how it is
bound to the record, including whether it describes plaintext or ciphertext.
The ledger currently supplies no agreed fields for these values; this tool
does not add them or change shared interfaces.

A caller deadline and a CLI-reported timeout are
recorded separately. Cancellation acknowledgement and a generic stream
failure do not confirm cancellation. The supported claims are limited to
the given fixture, peers and observation window.

#### Startup findings and test workaround

Earlier isolated runs encountered a 128-byte UNIX socket pathname, beyond the
Linux pathname socket limit (108 bytes including the terminating null). Short
node-specific `TMPDIR` paths resolved the observed bind failure. A separate
readiness check ran before the daemon created its client configuration; bounded
observation of configuration creation and successful runtime communication
replaced that premature check.

Storage 3.0.2 then returned an empty initialization error after approximately
1.003 seconds. Its pinned source uses a 1,000 ms callback deadline. Filesystem
measurements and an unfinished LevelDB metadata file supported a slow-metadata
hypothesis. Initialization succeeded with private tmpfs metadata and explicit
init-before-start ordering. These observations do not isolate filesystem
latency as the sole cause or explain the earlier signal 11 termination.

The tmpfs placement is a **laboratory workaround**, not durable application
storage. Metadata is volatile and is lost on host restart or namespace teardown.
Snapshots taken after confirmed shutdown preserve diagnostic evidence; they
are not crash recovery or a demonstrated application restore procedure. Block
data and permanent evidence remain on persistent storage. CLI 0.3.2 and its
pinned runtime remain the baseline.

A separate normal-disk comparison used the published CLI 0.4.0 bundle with
Storage 3.1.0 and backend 0.6.0-e614fea3. The first node rejected the old
configuration after 1.706 seconds. Removing the obsolete
`no-bootstrap-node` setting while keeping an empty bootstrap list let that
node initialize in 0.486 seconds on a fresh ext4 store. Its peer initialized in
0.601 seconds with its own store and only the first node as bootstrap.
The peer retrieved the 4 MiB fixture with matching completion, length, SHA-256
and bytes. Both nodes shut down cleanly. This experiment used a separate
runner. It shows normal-disk operation for the tested configuration and
bundle. The successful calls both took less than one second, so the comparison
cannot establish that the longer initialization timeout resolved the earlier
failure.

#### Historical standalone scenario results

The four live cases passed using the pinned CLI 0.3.2 bundle. Online and alternate
retrievals matched the synthetic originals. The retained case matched both
before and after B restarted using its existing store. All verified files
were 113 bytes and passed SHA-256 and a separate byte comparison. The
cold-offline case recorded a CLI dispatch timeout and a CID-specific
missing-manifest diagnostic from the backend, with no output. Its passing
verdict establishes the expected bounded failure, with wider availability
unknown.

Separate external experiments, whose probe scripts are not included in this
repository, rejected a wrong expected digest, rejected an
empty CID before dispatch, and detected the stopped receiver before dispatch.
A malformed CID produced a generic dispatch rejection, with the reason
visible in the daemon log. A valid CID with an inaccessible destination
produced an accepted dispatch followed by a failed completion. In the
interruption probe the caller deadline elapsed; cancellation was acknowledged
and a matching failure arrived afterward. The output was zero bytes before
cancellation and afterward, so neither cancellation as the cause of failure
nor interruption after positive byte progress was established.

The launcher records its original network namespace before running
`unshare`. This gives the preflight a comparison when the kernel denies
access to the namespace link for PID 1. The interface and route checks
still have to pass. These historical results apply to the standalone runtime;
these observations are separate from offline test results.


#### Historical external fault and interruption probes

The following were separately conducted external experiments. Their probe
scripts are not shipped here and the repository scenario command does not
reproduce these fault injections. Offline regression tests exercise simulated
failures and disposable Python processes, not these live LOGOS probes.

A fresh download from the documented release URL matched the archive and
AppImage checksums. The preparation recipe produced all six pinned file hashes
and the expected discovery layout. That prepared bundle completed the online
baseline retrieval and normal shutdown using CLI 0.3.2, Storage 3.0.2 and
backend 0.5.3-56854f4e.

The fault-path probe stopped the verified Storage host temporarily, removed
the daemon state file and terminated the verified daemon. An actual Storage
host survived. Cleanup identified and signalled the owned survivors through
PID descriptors, removed the listener and preserved the metadata snapshot.
A control process in the same session with a different launch token remained
alive through cleanup and was then stopped by its owning probe.

Two interruption attempts used fresh stores and a 32 MiB deterministic fixture.
The first reached its two-second deadline at zero bytes and did not establish
positive progress. In the second, the probe observed 131,072 bytes and paused
the verified origin Storage process to keep the transfer incomplete. At the
ten-second caller deadline the output was still 131,072 of 33,554,432 bytes.
Cancellation was acknowledged, a matching failed terminal arrived, and the
verifier published no output. The origin was resumed before normal cleanup.
The generic terminal error does not establish cancellation as its cause.
All test-owned live processes and listeners were removed. These observations
cover controlled origin suspension and rejection of partial output; packaged
application behavior and other interruption mechanisms remain unverified.

---

## E. Test in Basecamp

The path used for the Phase 3 demo is `lgs basecamp build --variant lgx` followed by `lgs basecamp install`, which builds the modules declared in `scaffold.toml` and installs them into the local Basecamp profiles. The manual steps below install the same packages by hand.

### Prerequisites

- Nix with flakes (`experimental-features = nix-command flakes`)
- Basecamp installed (portable download or Nix build)
- Matching LGX variant:
  - Dev Basecamp → need `-dev` variant (often via dual bundler)
  - Portable Basecamp → portable `.lgx`

### 1. Build packages

```bash
cd modules/sacco_core
nix build .#lgx
# Prefer dual bundle for Basecamp flexibility:
# nix bundle --bundler github:logos-co/nix-bundle-lgx/tutorial-v3#dual .#lib

cd ../sacco_ui
nix build .#lgx
```

### 2. Install into Basecamp

In Basecamp, use **Package Manager → Install LGX Package** and select the `.lgx` files.

### 3. Load and smoke-test

1. Restart Basecamp (or use Modules view → Load).
2. Confirm `sacco_core` under Core Modules and `sacco_ui` under UI Modules / Applications.
3. Open Transparent SACCO UI.
4. Set the ledger context (program, SACCO, fee payer and signer accounts) against the local sequencer from [deploy.md](./deploy.md).

### 4. Pass criteria (Phase 3 demo flow)

- Modules install without variant errors and the UI opens with the Member, Committee and Auditor tabs
- Committee tab: `RecordDeposit` saves a savings deposit
- Member tab: the deposit is visible and **Confirm deposit** marks it confirmed
- Committee tab: an expense is proposed, approved by the required approvers, and executed; its status shows the approval count
- Deposits and expenses are readable as public accounts on the local sequencer

These were last verified for the Phase 3 demo; see [screenshots/issue-5/](./screenshots/issue-5/). Private member balances (Phase 4) are not covered yet.

---

## F. Discovery test (published repo — later)

When `logos-repo.json` has a real `indexUrl`:

1. Basecamp → **Settings → Package Repositories → Add** your repo URL
2. Install Transparent SACCO from Applications
3. Same smoke tests as section E

---

## Suggested order

1. Basecamp stack rehearsal (A)
2. Prototype UX (B) if you care about screens
3. LEZ program tests + local deploy (C)
4. Package + install modules in Basecamp and run the demo flow (E)

The product records off-chain activity; do not add SACCO fund custody or transfers.
