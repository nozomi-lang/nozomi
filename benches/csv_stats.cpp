#include <algorithm>
#include <charconv>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

struct Stats {
    uint64_t rows = 0;
    uint64_t units = 0;
    uint64_t net_cents = 0;
    uint64_t max_net = 0;
};

std::string read(const char* path) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in) std::abort();
    std::string text(static_cast<size_t>(in.tellg()), '\0');
    in.seekg(0);
    in.read(text.data(), static_cast<std::streamsize>(text.size()));
    return text;
}

bool parse(std::string_view text, uint64_t& number) {
    auto [end, error] = std::from_chars(text.data(), text.data() + text.size(), number);
    return error == std::errc() && end == text.data() + text.size();
}

int main(int, char** args) {
    std::string file = read(args[1]);
    std::string_view text = file;
    text.remove_prefix(std::min(text.find('\n') + 1, text.size()));

    // The region and the category are next to each other, so both are one key.
    std::unordered_map<std::string_view, Stats> groups;
    while (!text.empty()) {
        size_t end = std::min(text.find('\n'), text.size());
        std::string_view line = text.substr(0, end);
        text.remove_prefix(std::min(end + 1, text.size()));

        std::string_view parts[6];
        size_t count = 0, start = 0;
        while (count < 7) {
            size_t comma = std::min(line.find(',', start), line.size());
            if (count < 6) parts[count] = line.substr(start, comma - start);
            ++count;
            if (comma == line.size()) break;
            start = comma + 1;
        }
        uint64_t units, price, discount;
        if (count != 6 || !parse(parts[3], units) || !parse(parts[4], price) || !parse(parts[5], discount)) continue;

        uint64_t net = units * price * (10000 - discount) / 10000;
        std::string_view key(parts[1].data(), parts[1].size() + 1 + parts[2].size());
        Stats& stats = groups[key];
        stats.rows += 1;
        stats.units += units;
        stats.net_cents += net;
        stats.max_net = std::max(stats.max_net, net);
    }

    std::vector<std::pair<std::string_view, Stats>> rows(groups.begin(), groups.end());
    std::sort(rows.begin(), rows.end(), [](const auto& a, const auto& b) { return a.first < b.first; });
    for (const auto& [key, stats] : rows) {
        std::printf("%.*s %llu %llu %llu %llu\n", static_cast<int>(key.size()), key.data(),
                    static_cast<unsigned long long>(stats.rows), static_cast<unsigned long long>(stats.units),
                    static_cast<unsigned long long>(stats.net_cents), static_cast<unsigned long long>(stats.max_net));
    }
}
