#pragma once
#include <array>
#include <cstdlib>
#include <cstring>
#include <string>
#include <nlohmann/json.hpp>
#ifdef __linux__
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>
#endif

namespace sacco_private {
// One connection per capability. Never send named accounts, keys or JSON input.
inline std::string request(unsigned char action, const std::string& reference) {
    const bool reading = action == 1 || action == 4;
    const std::string unavailable = reading
        ? R"({"status":"error","error":"Record unavailable"})"
        : R"({"status":"unknown","error":"Check report status before retrying"})";
#ifdef __linux__
    if (reference.size() != 64 || action < 1 || action > 4) return unavailable;
    std::array<unsigned char, 33> frame{};
    frame[0] = action;
    for (size_t i = 0; i < reference.size(); ++i) {
        const char c = reference[i];
        int n = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
        if (n < 0) return unavailable;
        auto& byte = frame[1 + i / 2];
        byte = (byte << 4) | n;
    }
    const char* path = std::getenv("SACCO_PRIVATE_SOCKET");
    sockaddr_un addr{};
    if (!path || *path != '/' || std::strlen(path) >= sizeof(addr.sun_path)) return unavailable;
    const std::string dir = std::string(path).substr(0, std::string(path).rfind('/'));
    struct stat st{};
    if (lstat(dir.c_str(), &st) || !S_ISDIR(st.st_mode) || st.st_uid != geteuid() || (st.st_mode & 077)) return unavailable;
    struct Connection {
        int fd;
        ~Connection() { if (fd >= 0) close(fd); }
    } link{socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0)};
    const timeval timeout{60, 0};
    if (link.fd < 0 || setsockopt(link.fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout)) ||
        setsockopt(link.fd, SOL_SOCKET, SO_SNDTIMEO, &timeout, sizeof(timeout))) return unavailable;
    addr.sun_family = AF_UNIX;
    std::memcpy(addr.sun_path, path, std::strlen(path) + 1);
    ucred peer{};
    socklen_t len = sizeof(peer);
    if (connect(link.fd, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) ||
        getsockopt(link.fd, SOL_SOCKET, SO_PEERCRED, &peer, &len) || peer.uid != geteuid() ||
        send(link.fd, frame.data(), frame.size(), MSG_NOSIGNAL) != static_cast<ssize_t>(frame.size()) ||
        shutdown(link.fd, SHUT_WR)) return unavailable;
    std::string response;
    char chunk[512];
    while (response.size() <= 1024) {
        const auto count = recv(link.fd, chunk, sizeof(chunk), 0);
        if (count < 0) return unavailable;
        if (!count) break;
        response.append(chunk, count);
    }
    if (response.size() > 1024) return unavailable;
    const auto data = nlohmann::json::parse(response, nullptr, false);
    if (!data.is_object()) return unavailable;
    if (!reading) {
        if (data.size() == 2 && data.contains("status") && data["status"] == "pending" &&
            data.contains("transaction") && data["transaction"].is_string()) return data.dump();
        return unavailable;
    }
    if (!data.contains("kind") || !data["kind"].is_string()) return unavailable;
    const auto amount = [&](const char* field) {
        if (!data.contains(field) || !data[field].is_string()) return false;
        const auto& s = data[field].get_ref<const std::string&>();
        return !s.empty() && s.size() <= 39 && s.find_first_not_of("0123456789") == std::string::npos;
    };
    const auto& kind = data["kind"];
    if ((kind == "balances" && data.size() == 3 && amount("savings") && amount("shares")) ||
        (kind == "disbursement" && data.size() == 2 && amount("principal")) ||
        (kind == "repayment" && data.size() == 2 && amount("amount")) ||
        (kind == "deposit" && data.size() == 4 && amount("amount") && data.contains("category") &&
         (data["category"] == "Savings" || data["category"] == "ShareCapital") &&
         data.contains("confirmed") && data["confirmed"].is_boolean()) ||
        (kind == "loan" && data.size() == 4 && amount("principal") && amount("repaid") &&
         data.contains("status") && (data["status"] == "Applied" || data["status"] == "Approved" ||
         data["status"] == "Rejected" || data["status"] == "Disbursed" ||
         data["status"] == "Repaid"))) return data.dump();
#endif
    return unavailable;
}
} // namespace sacco_private
