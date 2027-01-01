# sacco_ui

Logos **UI module** (QML) for Transparent SACCO.

The product records off-chain deposits, loans, and expenses on LEZ. SACCO
money is not deposited into or transferred by this application.

## Role

Desktop UI hosted by Basecamp or `logos-standalone-app`. Calls `sacco_core` through the Logos bridge (`logos.callModule`) — QML stays sandboxed (no direct network).

## Screens

`qml/Main.qml` sets the ledger context (program, SACCO, fee payer and signer accounts) and hosts three role tabs:

- **Member** opens public totals. Click **Refresh totals** to read the configured SACCO. Missing or unsafe numbers appear as a dash. Use a one-time member reference and **View record** for an authorized private read. This requires a trusted wallet session and a separate enrolled signer. Only fictional enrollment is provided in the pilot.
- **Committee** keeps public expense controls. For a grouped report, verify the period and action in the trusted wallet. Select **Freeze**, enter its one-time reference and click **Submit Freeze**. Wait for wallet confirmation. Use a fresh settlement reference for **Settle**. Pending means the wallet still needs to confirm the result. Check an unknown outcome before retrying. No money moves.
- **Auditor** shows the number of recent public transactions. Enter a supervisor reference and click **View record**. Only one record appears. Click **Clear** or switch tabs to hide it. The screen also clears after 60 seconds.

Tabs select tools. The trusted wallet decides access. Treat each reference like a password. Never share it in screenshots or messages. The app cannot issue references. Wallet actions need a configured local Linux wallet host. The standard Basecamp entry point keeps individual writes disabled. The separate [local Qt pilot](../../docs/phase4-acceptance.md) lets a wallet user sign prepared private actions and tests automatic delivery.

Run the offscreen test from the repository root with PySide6 Essentials installed using python modules/sacco_ui/tests/privacy.py. It uses fictional responses and sends nothing to LEZ.

## Build / preview

```bash
cd modules/sacco_ui
# After nix flake lock resolves local sacco_core:
nix run                 # preview via logos-standalone-app
nix build .#lgx         # package for Basecamp
```

Declare `sacco_core` as a dependency in `metadata.json` (already set). Point the flake input at a published GitHub URL when you stop using `path:../sacco_core`.
