#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

std::string read(const char* path) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in) std::abort();
    std::string text(static_cast<size_t>(in.tellg()), '\0');
    in.seekg(0);
    in.read(text.data(), static_cast<std::streamsize>(text.size()));
    return text;
}

bool is_space(char c) { return c == ' ' || (c >= '\t' && c <= '\r'); }

int main(int, char** args) {
    std::string text = read(args[1]);
    for (char& c : text) {
        if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
    }

    std::unordered_map<std::string_view, uint32_t> counts;
    const char *at = text.data(), *end = at + text.size();
    while (true) {
        while (at < end && is_space(*at)) ++at;
        if (at == end) break;
        const char* start = at;
        while (at < end && !is_space(*at)) ++at;
        ++counts[std::string_view(start, static_cast<size_t>(at - start))];
    }

    std::vector<std::pair<std::string_view, uint32_t>> pairs(counts.begin(), counts.end());
    std::sort(pairs.begin(), pairs.end(), [](const auto& a, const auto& b) {
        return a.second != b.second ? a.second > b.second : a.first < b.first;
    });
    for (size_t i = 0; i < std::min<size_t>(20, pairs.size()); ++i) {
        std::printf("%7u  %.*s\n", pairs[i].second, static_cast<int>(pairs[i].first.size()), pairs[i].first.data());
    }
}
