#include "lez_core_module.h"
#include <cassert>
#include <algorithm>
#include <fstream>
#include <iterator>
#include <string>
#include <vector>

static std::string roles;
static std::vector<uint8_t> fixture;
static bool failSend = false;
static int failAt = -1, sends = 0, released = 0;
extern "C" {
void wallet_ffi_destroy(WalletHandle*) {}
void wallet_ffi_free_account_identity(FfiAccountIdentity*) { ++released; }
void wallet_ffi_free_transaction_result(FfiTransactionResult*) {}
WalletFfiError wallet_ffi_resolve_public_account(FfiBytes32 id, bool sign, FfiAccountIdentity* out) {
    if (int(roles.size()) == failAt) return ACCOUNT_NOT_FOUND;
    out->kind = sign ? PUBLIC : PUBLIC_NO_SIGN;
    out->account_id = id;
    roles += sign ? 'S' : 'P';
    return SUCCESS;
}
WalletFfiError wallet_ffi_resolve_private_account(WalletHandle*, FfiBytes32 id, FfiAccountIdentity* out) {
    if (int(roles.size()) == failAt) return ACCOUNT_NOT_FOUND;
    out->kind = PRIVATE_OWNED;
    out->account_id = id;
    roles += 'X';
    return SUCCESS;
}
WalletFfiError wallet_ffi_send_generic_private_transaction(
    WalletHandle*, const FfiAccountMention* accounts, uintptr_t count, const uint8_t* bytes, uintptr_t size,
    const FfiProgramWithDependencies*, FfiTransactionResult* out) {
    if (!fixture.empty()) {
        assert(count == 9 && roles == "XPPPPPPSS");
        for (size_t i = 0; i < count; ++i) {
            const auto& identity = accounts[i].identity;
            assert(identity.kind == (i == 0 ? PRIVATE_OWNED : i < 7 ? PUBLIC_NO_SIGN : PUBLIC));
            assert(std::equal(identity.account_id.data, identity.account_id.data + 32, fixture.data() + i * 32));
            for (auto b : accounts[i].program_account_id.data) assert(b == 0xaa);
        }
        assert(size == fixture.size() - 288 && std::equal(bytes, bytes + size, fixture.data() + 288));
    } else assert(count >= 2 && count <= 7);
    ++sends;
    if (failSend) return ACCOUNT_NOT_FOUND;
    static FfiBytes32 secret{};
    static char hash[] = "test-hash";
    out->success = true;
    out->tx_hash = hash;
    out->secrets_data = &secret;
    out->secrets_size = 1;
    return SUCCESS;
}
}

static void grouped(LEZCoreModule& wallet, const std::string& path) {
    std::ifstream input(path, std::ios::binary);
    fixture.assign(std::istreambuf_iterator<char>(input), std::istreambuf_iterator<char>());
    assert(fixture.size() > 9 * 32 + 5);
    std::vector<std::string> ids(9);
    constexpr char hex[] = "0123456789abcdef";
    for (size_t i = 0; i < 9 * 32; ++i) {
        ids[i / 32] += hex[fixture[i] >> 4];
        ids[i / 32] += hex[fixture[i] & 15];
    }
    const auto kind = std::string(R"({"kind":"disclosed","account_id":")") + std::string(64, 'a') + R"("})";
    std::vector<uint8_t> instruction(fixture.begin() + 288, fixture.end());
    const int before = sends;
    auto submit = [&] {
        roles.clear();
        released = 0;
        auto result = nlohmann::json::parse(wallet.send_sacco_grouped_totals(ids, instruction, {2}, kind));
        assert(!result.contains("secrets"));
        return result;
    };
    for (failAt = 0; failAt < 9; ++failAt) {
        assert(!submit().at("success") && sends == before && released == failAt);
    }
    failAt = -1;
    const auto reviewer = ids.back();
    ids.back() = ids[7];
    assert(!submit().at("success") && released == 8);
    ids.pop_back();
    assert(!submit().at("success"));
    ids.push_back(reviewer);
    instruction[0] ^= 1;
    assert(!submit().at("success"));
    instruction[0] ^= 1;
    instruction[1] ^= 1;
    assert(!submit().at("success") && sends == before);
    instruction[1] ^= 1;
    auto ok = submit();
    assert(ok.at("success") && ok.at("tx_hash") == "test-hash" && released == 9 && sends == before + 1);
    failSend = true;
    assert(!submit().at("success") && released == 9 && sends == before + 2);
    failSend = false;
}

int main(int argc, char** argv) {
    LEZCoreModule wallet;
    std::vector<std::string> ids;
    for (char c : std::string("abcde1")) ids.emplace_back(64, c);
    const std::string kind = "{\"kind\":\"disclosed\",\"account_id\":\"" + std::string(64, 'f') + "\"}";
    auto submit = [&] {
        roles.clear();
        released = 0;
        return nlohmann::json::parse(wallet.send_sacco_deposit(ids, {1}, {2}, kind));
    };
    auto ok = submit();
    assert(ok.at("success") && ok.at("tx_hash") == "test-hash" && !ok.contains("secrets"));
    assert(roles == "PXXSXP" && released == 6 && sends == 1);
    for (int slot : {1, 2, 4}) {
        failAt = slot;
        assert(!submit().at("success"));
        assert(released == slot && sends == 1);
    }
    failAt = -1;
    ids[4] = std::string(64, 'A');
    assert(!submit().at("success") && released == 4 && sends == 1);
    ids.pop_back();
    assert(!submit().at("success") && sends == 1);
    assert(!nlohmann::json::parse(wallet.send_sacco_deposit({}, {}, {}, kind)).at("success"));
    assert(sends == 1);

    ids.clear();
    for (char c : std::string("abcde")) ids.emplace_back(64, c);
    auto enroll = [&] {
        roles.clear();
        released = 0;
        return nlohmann::json::parse(wallet.send_sacco_member(ids, {1}, {2}, kind));
    };
    auto registered = enroll();
    assert(registered.at("success") && registered.at("tx_hash") == "test-hash");
    assert(!registered.contains("secrets") && roles == "PXSXP" && released == 5 && sends == 2);
    for (int slot : {1, 3}) {
        failAt = slot;
        assert(!enroll().at("success") && released == slot && sends == 2);
    }
    failAt = -1;
    ids[3] = std::string(64, 'B');
    assert(!enroll().at("success") && released == 3 && sends == 2);
    ids.pop_back();
    assert(!enroll().at("success") && sends == 2);

    ids.clear();
    for (char c : std::string("abc")) ids.emplace_back(64, c);
    auto confirm = [&] {
        roles.clear();
        released = 0;
        return nlohmann::json::parse(wallet.send_sacco_confirmation(ids, {1}, {2}, kind));
    };
    auto confirmed = confirm();
    assert(confirmed.at("success") && confirmed.at("tx_hash") == "test-hash");
    assert(!confirmed.contains("secrets") && roles == "XXX" && released == 3 && sends == 3);
    for (int slot : {0, 1, 2}) {
        failAt = slot;
        assert(!confirm().at("success") && released == slot && sends == 3);
    }
    failAt = -1;
    ids[2] = std::string(64, 'B');
    assert(!confirm().at("success") && released == 2 && sends == 3);
    ids.pop_back();
    assert(confirm().at("success") && roles == "XX" && released == 2 && sends == 4);
    ids.pop_back();
    assert(!confirm().at("success") && sends == 4);

    ids.clear();
    for (char c : std::string("abcd")) ids.emplace_back(64, c);
    auto applyLoan = [&] {
        roles.clear();
        released = 0;
        return nlohmann::json::parse(wallet.send_sacco_application(ids, {1}, {2}, kind));
    };
    auto applied = applyLoan();
    assert(applied.at("success") && applied.at("tx_hash") == "test-hash");
    assert(!applied.contains("secrets") && roles == "PXXX" && released == 4 && sends == 5);
    for (int slot : {1, 2, 3}) {
        failAt = slot;
        assert(!applyLoan().at("success") && released == slot && sends == 5);
    }
    failAt = -1;
    ids[3] = std::string(64, 'B');
    assert(!applyLoan().at("success") && released == 3 && sends == 5);
    ids.pop_back();
    assert(applyLoan().at("success") && roles == "PXX" && released == 3 && sends == 6);
    ids.pop_back();
    assert(!applyLoan().at("success") && sends == 6);

    auto vote = [&](uint8_t decision = 9) {
        roles.clear();
        released = 0;
        return nlohmann::json::parse(wallet.send_sacco_loan_vote(ids, {decision}, {2}, kind));
    };
    assert(!vote().at("success") && sends == 6);
    ids.emplace_back(64, 'c');
    auto approved = vote();
    assert(approved.at("success") && approved.at("tx_hash") == "test-hash");
    assert(!approved.contains("secrets") && roles == "PXS" && released == 3 && sends == 7);
    failAt = 1;
    assert(!vote().at("success") && roles == "P" && released == 1 && sends == 7);
    failAt = -1;
    ids[2] = std::string(64, 'B');
    assert(!vote().at("success") && released == 2 && sends == 7);
    ids[2] = std::string(64, 'c');
    failAt = 1;
    assert(!vote(10).at("success") && roles == "P" && released == 1 && sends == 7);
    failAt = -1;
    auto rejected = vote(10);
    assert(rejected.at("success") && !rejected.contains("secrets"));
    assert(roles == "PXS" && released == 3 && sends == 8);

    ids.clear();
    for (char c : std::string("abcdef1")) ids.emplace_back(64, c);
    auto payment = [&](uint8_t decision) {
        roles.clear();
        released = 0;
        return nlohmann::json::parse(wallet.send_sacco_loan_payment(ids, {decision}, {2}, kind));
    };
    for (uint8_t decision : {11, 12}) {
        const int before = sends;
        for (int slot : {1, 2, 4, 5}) {
            failAt = slot;
            assert(!payment(decision).at("success") && released == slot && sends == before);
        }
        failAt = -1;
        auto result = payment(decision);
        assert(result.at("success") && !result.contains("secrets") && sends == before + 1);
        assert(roles == "PXXSXXP" && released == 7);
        ids[5] = std::string(64, 'B');
        assert(!payment(decision).at("success") && released == 5 && sends == before + 1);
        ids.pop_back();
        assert(!payment(decision).at("success") && sends == before + 1);
        ids[5] = std::string(64, 'f');
        ids.emplace_back(64, '1');
    }
    assert(sends == 10);
    if (argc == 2) {
        grouped(wallet, std::string(argv[1]) + "/freeze");
        grouped(wallet, std::string(argv[1]) + "/settle");
    }
}
