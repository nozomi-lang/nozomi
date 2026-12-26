#include <charconv>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <string>
#include <vector>

std::string read(const char* path) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in) std::abort();
    std::string text(static_cast<size_t>(in.tellg()), '\0');
    in.seekg(0);
    in.read(text.data(), static_cast<std::streamsize>(text.size()));
    return text;
}

int main(int, char** args) {
    std::string text = read(args[1]);
    std::vector<double> numbers;
    const char *at = text.data(), *end = at + text.size();
    while (at < end) {
        double number;
        auto [next, error] = std::from_chars(at, end, number);
        if (error != std::errc() || next == end || *next != '\n') std::abort();
        numbers.push_back(number);
        at = next + 1;
    }

    uint64_t fingerprint = 0;
    for (double number : numbers) {
        fingerprint = fingerprint * 1000003 + static_cast<uint64_t>(static_cast<int64_t>(number * 4503599627370496.0));
    }
    std::printf("%zu %lld\n", numbers.size(), static_cast<long long>(fingerprint));
}
