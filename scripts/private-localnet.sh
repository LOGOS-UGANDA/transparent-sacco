#!/usr/bin/env bash
# Linux pilot. Deposit and grouped modes deploy only to a fresh local sequencer.
set -euo pipefail
umask 077
: "${CARGO_TARGET_DIR:?set an absolute Linux build directory}"
: "${LEZ_SOURCE:?point to the pinned LEZ v0.3.1 source}"
seq="$CARGO_TARGET_DIR/debug/sequencer_service"
host="$CARGO_TARGET_DIR/debug/examples/local_wallet_host"
mode=${1:---check}
[[ "$mode" == --check || "$mode" == --sequencer-only || "$mode" == --deposit || "$mode" == --grouped ]] || exit 2
if [[ "$mode" == --deposit || "$mode" == --grouped ]]; then
    host="$CARGO_TARGET_DIR/debug/examples/private_receipt"
    : "${SACCO_GUEST_ELF:?compiled SACCO program required}" "${JSON_HPP:?JSON header required}"
fi
[[ -x "$seq" && ( "$mode" == --sequencer-only || -x "$host" ) ]] || { echo "Build the standalone sequencer and host first" >&2; exit 1; }
[[ "$CARGO_TARGET_DIR" == /home/* ]] || exit 1
space() {
    for volume in /mnt/c /mnt/f; do
        [[ -d "$volume" ]] || continue
        minimum=620000000
        if [[ "$volume" == /mnt/c ]]; then minimum=5500000000; fi
        if (( $(df -B1 --output=avail "$volume" | tail -1) < minimum )); then
            echo "Insufficient free space on $volume" >&2
            return 1
        fi
    done
}
space
run=$(mktemp -d "$CARGO_TARGET_DIR/net.XXXXXX")
echo "Isolated localnet: $run"
export RISC0_DEV_MODE=1 NO_PROXY=127.0.0.1,localhost no_proxy=127.0.0.1,localhost
unset HTTP_PROXY HTTPS_PROXY ALL_PROXY http_proxy https_proxy all_proxy
if [[ "$mode" == --deposit || "$mode" == --grouped ]]; then
    export SACCO_PILOT_APP
    SACCO_PILOT_APP=$(bash modules/sacco_core/privacy/test_bridge.sh "$JSON_HPP" --app-only)
    if [[ ${SACCO_UI_READS:-} == 1 && ${SACCO_UI_PILOT:-} == 1 ]]; then
        export SACCO_NATIVE_APP="$SACCO_PILOT_APP"
        SACCO_PILOT_APP="$run/qt-wallet"
        printf "%s\n" "#!/bin/bash" "exec python3 modules/sacco_ui/session.py" > "$SACCO_PILOT_APP"
        chmod 700 "$SACCO_PILOT_APP"
    fi
    "$host" prepare "$run/host"
fi
python3 - "$LEZ_SOURCE" "$run" <<'PY'
import json, pathlib, socket, sys
src, run = map(pathlib.Path, sys.argv[1:])
for port in [3040, 9000]:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", port))
base = json.loads((src / "lez/sequencer/service/configs/debug/sequencer_config.json").read_text())
# Only the pinned local test channel and its public parameters are needed.
bedrock = {k: base["bedrock_config"][k] for k in ("channel_id", "funding_key", "channel_params")}
bedrock["node_url"] = "http://127.0.0.1:18080"
home = run / "ledger"
home.mkdir(mode=0o700)
config = dict(home=str(home), max_num_tx_in_block=20, max_block_size="1 MiB",
              mempool_max_size=1000, block_create_timeout="15s",
              retry_pending_blocks_timeout="5s", bedrock_config=bedrock,
              genesis=[], gossip=None, metrics_address="127.0.0.1:9000")
if (run / "payer").exists():
    payer = (run / "payer").read_text().strip()
    assert payer.isalnum() and 32 <= len(payer) <= 44
    config["genesis"] = [dict(supply_account=dict(account_id=payer, balance=10**13))]
    config["block_create_timeout"] = "2s"
(run / "config.json").write_text(json.dumps(config))
PY
"$seq" "$run/config.json" --listen-address 127.0.0.1 --port 3040 \
    --metrics-address 127.0.0.1:9000 > "$run/sequence.log" 2>&1 &
pid=$!
stop() {
    if kill -0 "$pid" 2>/dev/null; then kill -TERM "$pid"; fi
    wait "$pid" || true
}
trap stop EXIT
for i in {1..60}; do
    kill -0 "$pid" 2>/dev/null || { echo "Sequencer stopped. Inspect $run/sequence.log"; exit 1; }
    if curl -fsS --max-time 2 -H 'Content-Type: application/json' \
       --data '{"jsonrpc":"2.0","method":"checkHealth","params":[],"id":1}' \
       http://127.0.0.1:3040 2>/dev/null | python3 -c 'import json,sys; d=json.load(sys.stdin); sys.exit(not ("result" in d and d.get("id")==1 and "error" not in d))' 2>/dev/null; then
        echo "Standalone sequencer health OK"
        if [[ "$mode" == --sequencer-only ]]; then exit 0; fi
        space
        if [[ "$mode" == --deposit || "$mode" == --grouped ]]; then
            action=verify
            if [[ "$mode" == --grouped ]]; then action=grouped; fi
            timeout 450 "$host" "$action" "$run/host" | sed '/^Transaction data is /d'
        else
            timeout 90 "$host" "$run/host"
        fi
        exit 0
    fi
    sleep 1
done
echo "RPC health check timed out" >&2
exit 1
