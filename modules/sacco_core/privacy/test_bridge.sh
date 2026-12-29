#!/usr/bin/env bash
# From the project root, with the single-header nlohmann JSON path as argument.
set -euo pipefail
: "${CARGO_TARGET_DIR:?absolute scratch directory}" "${1:?path to json.hpp}"
out=$(mktemp -d "$CARGO_TARGET_DIR/bridge.XXXXXX")
mkdir "$out/nlohmann"
cp "$1" "$out/nlohmann/json.hpp"
echo '#pragma once
#define logos_events public
struct LogosModuleContext {};' > "$out/logos_module_context.h"
src=modules/sacco_core/src
{
    echo '#include "sacco_core_impl.h"
#include "private_wallet.h"
#include <iostream>
#include <cassert>'
    sed -n '/^std::string SaccoCoreImpl::\(readMemberRecord\|inspectPrivateRecord\|freezeGroupedReport\|settleGroupedReport\)(/,/^}/p' "$src/sacco_core_impl.cpp"
    echo 'int main(){
        SaccoCoreImpl app;
        int op;
        std::string ref;
        if (!(std::cin >> op >> ref)) return 1;
        assert(app.inspectPrivateRecord("invalid").find("unavailable") != std::string::npos);
        std::cout << (op == 4 ? app.readMemberRecord(ref) :
                      op == 1 ? app.inspectPrivateRecord(ref) :
                      op == 2 ? app.freezeGroupedReport(ref) : app.settleGroupedReport(ref));
    }'
} > "$out/app.cpp"
g++ -std=c++20 -I"$out" -I"$src" "$out/app.cpp" -o "$out/app"
if [[ ${2:-} == --app-only ]]; then
    echo "$out/app"
    exit 0
fi
cd programs
SACCO_BRIDGE_TEST_DIR="$out" cargo test --locked -p sacco_ledger_local_client --lib -- --include-ignored
