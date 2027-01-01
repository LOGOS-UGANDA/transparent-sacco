#!/usr/bin/env bash
# Run from the repository root with the pinned module, LEZ source and JSON header.
set -euo pipefail
: "${CARGO_TARGET_DIR:?set a scratch build directory}"
: "${1:?LEZ module source}" "${2:?LEZ source}" "${3:?nlohmann json.hpp}"
free -h; df -h /
out=$(mktemp -d "$CARGO_TARGET_DIR/a1.XXXXXX")
echo "$out"
dir=modules/sacco_core/privacy
mkdir -p "$out/nlohmann"
cp "$3" "$out/nlohmann/json.hpp"
cp -r "$1/src" "$out/"
patch -d "$out" -p1 --fuzz=0 < "$dir/lez-core.patch"
echo '#include <nlohmann/json.hpp>
using LogosList = nlohmann::json;' > "$out/logos_json.h"
echo '#pragma once
#define logos_events public
#include <string>
struct LogosModuleContext {bool isContextReady(){return false;} std::string instancePersistencePath(){return {};}};' > "$out/logos_module_context.h"
flags=(-std=c++20 -ffunction-sections -fdata-sections -Wl,--gc-sections -I"$out" -I"$out/src" -I"$2/lez/wallet-ffi")
g++ "${flags[@]}" "$out/src/lez_core_module.cpp" "$dir/test_wallet.cpp" -o "$out/wallet"
if [[ ${SACCO_TEST_GROUPED:-0} == 1 ]]; then
    (cd programs && SACCO_WALLET_FIXTURES="$out" cargo test --locked -p sacco_ledger_program --test grouped_reporting -- --include-ignored)
    "$out/wallet" "$out"
    echo 'Grouped freeze and settlement requests reached the simulated private sender OK'
else
    "$out/wallet"
fi
echo 'Wallet roles, cleanup, alias, missing private accounts, secret filtering OK'
# Compile the actual entry point and the public sender up to context access.
# Reaching the rest of the sender aborts the test.
(python3 - <<'PY'
from pathlib import Path
p=Path('modules/sacco_core/src/sacco_core_impl.cpp').read_text()
print('#include <nlohmann/json.hpp>\n#include <cassert>\n#include "sacco_core_impl.h"\nusing json=nlohmann::json;')
for name in ['instructionName','errorJson','SaccoCoreImpl::addMember','SaccoCoreImpl::recordDeposit','SaccoCoreImpl::confirmDeposit','SaccoCoreImpl::applyLoan','SaccoCoreImpl::approveLoan','SaccoCoreImpl::rejectLoan','SaccoCoreImpl::disburseLoan','SaccoCoreImpl::recordRepayment']:
 a=p.index('std::string '+name+'(')
 print(p[a:p.index('\n}',a)+2])
a=p.index('std::string SaccoCoreImpl::dispatchInstruction(')
print(p[a:p.index('    if (!isContextReady()',a)]+'    std::abort();\n}')
print('''int main(){
 SaccoCoreImpl app;
for(auto name: {"PublishGroupedTotals","publish_grouped_totals","publishGroupedTotals"}) {
    auto response = app.dispatchInstruction(name, R"({"private_v1":"secret-review"})");
    assert(json::parse(response)["status"]=="error" && response.find("secret-review")==std::string::npos);
}
 auto repaid=app.recordRepayment("member123","loan456","50000","secret-ref");
 assert(json::parse(repaid)["status"]=="error");
 for(auto field: {"member123","loan456","50000","secret-ref"}) assert(repaid.find(field)==std::string::npos);
 for(auto name: {"RecordRepayment","record_repayment","recordRepayment"}) assert(json::parse(app.dispatchInstruction(name,"{}"))["status"]=="error");
 auto paid=app.disburseLoan("member123","loan456","bafy-private","200000");
 assert(json::parse(paid)["status"]=="error");
 for(auto field: {"member123","loan456","bafy-private","200000"}) assert(paid.find(field)==std::string::npos);
 for(auto name: {"DisburseLoan","disburse_loan","disburseLoan"}) assert(json::parse(app.dispatchInstruction(name,"{}"))["status"]=="error");
 auto rejection=app.rejectLoan("loan456");
 assert(json::parse(rejection)["status"]=="error" && rejection.find("loan456")==std::string::npos);
 for(auto name: {"RejectLoan","reject_loan","rejectLoan"}) assert(json::parse(app.dispatchInstruction(name,"{}"))["status"]=="error");
 auto vote=app.approveLoan("loan456");
 assert(json::parse(vote)["status"]=="error" && vote.find("loan456")==std::string::npos);
 for(auto name: {"ApproveLoan","approve_loan","approveLoan"}) assert(json::parse(app.dispatchInstruction(name,"{}"))["status"]=="error");
 auto application=app.applyLoan("member123","loan456","200000","school fees");
 assert(json::parse(application)["status"]=="error");
 for(auto field: {"member123","loan456","200000","school fees"}) assert(application.find(field)==std::string::npos);
 for(auto name: {"ApplyLoan","apply_loan","applyLoan"}) assert(json::parse(app.dispatchInstruction(name,"{}"))["status"]=="error");
 auto confirmed=app.confirmDeposit("receipt123","member123");
 assert(json::parse(confirmed)["status"]=="error");
 for(auto field: {"receipt123","member123"}) assert(confirmed.find(field)==std::string::npos);
 for(auto name: {"ConfirmDeposit","confirm_deposit","confirmDeposit"}) assert(json::parse(app.dispatchInstruction(name,"{}"))["status"]=="error");
 auto registration=app.addMember("member123","secret-id");
 assert(json::parse(registration)["status"]=="error");
 for(auto field: {"member123","secret-id"}) assert(registration.find(field)==std::string::npos);
 for(auto name: {"AddMember","add_member","addMember"}) assert(json::parse(app.dispatchInstruction(name,"{}"))["status"]=="error");
 auto response=app.recordDeposit("member123","receipt123","74321","Savings","REF123");
 assert(json::parse(response)["status"]=="error");
 for(auto field: {"member123","receipt123","74321","Savings","REF123"}) assert(response.find(field)==std::string::npos);
 for(auto name: {"RecordDeposit","record_deposit","recordDeposit"}) assert(json::parse(app.dispatchInstruction(name,"{}"))["status"]=="error");
}''')
PY
) > "$out/guard.cpp"
sed 's/^private:/public:/' modules/sacco_core/src/sacco_core_impl.h > "$out/sacco_core_impl.h"
g++ "${flags[@]}" "$out/guard.cpp" -o "$out/guard"
"$out/guard"
echo "Public dispatch blocked for registration, deposit, confirmation, application, approval, rejection, disbursement, repayment and grouped totals OK"
