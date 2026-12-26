#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/socket.h>
#include <unistd.h>

#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <optional>
#include <string>
#include <string_view>
#include <thread>
#include <utility>
#include <vector>

void check(bool worked) {
    if (!worked) std::abort();
}

char lower(char c) { return c >= 'A' && c <= 'Z' ? static_cast<char>(c + 'a' - 'A') : c; }

size_t content_length(std::string_view headers) {
    constexpr std::string_view needle = "content-length:";
    for (size_t i = 0; i + needle.size() < headers.size(); ++i) {
        size_t same = 0;
        while (same < needle.size() && lower(headers[i + same]) == needle[same]) ++same;
        if (same < needle.size()) continue;
        size_t at = i + needle.size(), value = 0;
        while (headers[at] == ' ' || headers[at] == '\t') ++at;
        while (headers[at] >= '0' && headers[at] <= '9') value = value * 10 + static_cast<size_t>(headers[at++] - '0');
        return value;
    }
    return 0;
}

// The length of the headers and of the body, once all of a message is there.
std::optional<std::pair<size_t, size_t>> message(std::string_view pending) {
    size_t end = pending.find("\r\n\r\n");
    if (end == pending.npos) return {};
    size_t head = end + 4, body = content_length(pending.substr(0, head));
    if (pending.size() < head + body) return {};
    return std::pair(head, body);
}

void write_all(int socket, std::string_view text) {
    while (!text.empty()) {
        ssize_t count = write(socket, text.data(), text.size());
        check(count > 0);
        text.remove_prefix(static_cast<size_t>(count));
    }
}

// Whether there was more to read.
bool read_more(int socket, std::string& pending) {
    char chunk[4096];
    ssize_t count = read(socket, chunk, sizeof chunk);
    check(count >= 0);
    pending.append(chunk, static_cast<size_t>(count));
    return count > 0;
}

void send_at_once(int socket) {
    int on = 1;
    check(setsockopt(socket, IPPROTO_TCP, TCP_NODELAY, &on, sizeof on) == 0);
}

size_t client(sockaddr_in address) {
    int server = socket(AF_INET, SOCK_STREAM, 0);
    check(server >= 0 && connect(server, reinterpret_cast<sockaddr*>(&address), sizeof address) == 0);
    send_at_once(server);
    std::string request =
        "POST /echo HTTP/1.1\r\nHost: localhost\r\nContent-Length: 64\r\nConnection: keep-alive\r\n\r\n" +
        std::string(64, 'x');
    std::string pending;
    size_t total = 0;
    for (int i = 0; i < 500; ++i) {
        write_all(server, request);
        while (true) {
            if (auto found = message(pending)) {
                total += found->second;
                pending.erase(0, found->first + found->second);
                break;
            }
            check(read_more(server, pending));
        }
    }
    close(server);
    return total;
}

void serve(int client) {
    send_at_once(client);
    std::string pending, response;
    while (true) {
        if (auto found = message(pending)) {
            auto [head, body] = *found;
            response = "HTTP/1.1 200 OK\r\nContent-Length: " + std::to_string(body) + "\r\nConnection: keep-alive\r\n\r\n";
            response.append(pending, head, body);
            write_all(client, response);
            pending.erase(0, head + body);
        } else if (!read_more(client, pending)) {
            break;
        }
    }
    close(client);
}

int main() {
    int listener = socket(AF_INET, SOCK_STREAM, 0);
    sockaddr_in address{};
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    socklen_t size = sizeof address;
    check(listener >= 0 && bind(listener, reinterpret_cast<sockaddr*>(&address), size) == 0);
    check(listen(listener, 128) == 0 && getsockname(listener, reinterpret_cast<sockaddr*>(&address), &size) == 0);

    unsigned count = 4 * std::thread::hardware_concurrency();
    std::atomic<size_t> total = 0;
    std::vector<std::thread> threads;
    for (unsigned i = 0; i < count; ++i) threads.emplace_back([&] { total += client(address); });
    for (unsigned i = 0; i < count; ++i) {
        int client = accept(listener, nullptr, nullptr);
        check(client >= 0);
        threads.emplace_back(serve, client);
    }
    for (std::thread& thread : threads) thread.join();
    std::printf("%zu\n", total.load());
}
