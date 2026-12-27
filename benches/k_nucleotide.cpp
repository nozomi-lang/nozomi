#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <iterator>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

using Counts = std::unordered_map<uint64_t, uint32_t>;

constexpr char LETTERS[] = "ACTG";

// The number of a letter in `LETTERS`: two of its bits, also of a small letter.
static uint8_t number(char letter) {
    return static_cast<uint8_t>(letter >> 1 & 3);
}

// The letters of the sequence `THREE`, as numbers.
static std::vector<uint8_t> sequence_of(std::string_view text) {
    std::vector<uint8_t> out;
    bool is_inside = false;
    while (!text.empty()) {
        std::string_view line = text.substr(0, text.find('\n'));
        text.remove_prefix(std::min(text.size(), line.size() + 1));
        if (line.starts_with('>')) {
            is_inside = line.starts_with(">THREE");
        } else if (is_inside) {
            size_t at = out.size();
            out.resize(at + line.size());
            std::transform(line.begin(), line.end(), out.begin() + static_cast<ptrdiff_t>(at), number);
        }
    }
    return out;
}

// How often each part of so many letters is there. A key has two bits for each letter.
static Counts count(const std::vector<uint8_t>& sequence, size_t size) {
    Counts counts;
    const uint64_t mask = (uint64_t{1} << (2 * size)) - 1;
    uint64_t key = 0;
    size_t left = size;
    for (uint8_t letter : sequence) {
        key = (key << 2 | letter) & mask;
        if (left > 1) {
            --left;
        } else {
            ++counts[key];
        }
    }
    return counts;
}

static std::string name(uint64_t key, size_t size) {
    std::string out;
    for (size_t i = 1; i <= size; ++i) out += LETTERS[key >> (2 * (size - i)) & 3];
    return out;
}

static void print_all(const std::vector<uint8_t>& sequence, size_t size) {
    std::vector<std::pair<uint32_t, std::string>> rows;
    for (auto [key, n] : count(sequence, size)) rows.emplace_back(n, name(key, size));
    std::sort(rows.begin(), rows.end(), [](const auto& a, const auto& b) {
        return a.first != b.first ? a.first > b.first : a.second < b.second;
    });

    const double total = static_cast<double>(sequence.size() + 1 - size);
    for (const auto& [n, text] : rows) std::printf("%s %.3f\n", text.c_str(), 100.0 * n / total);
    std::printf("\n");
}

static void print_one(const std::vector<uint8_t>& sequence, std::string_view part) {
    uint64_t key = 0;
    for (char letter : part) key = key << 2 | number(letter);
    const Counts counts = count(sequence, part.size());
    const auto found = counts.find(key);
    std::printf("%u\t%s\n", found == counts.end() ? 0 : found->second, part.data());
}

int main(int argc, char** argv) {
    if (argc < 2) return 1;
    std::ifstream file(argv[1], std::ios::binary | std::ios::ate);
    if (!file) return 1;
    std::string text(static_cast<size_t>(file.tellg()), '\0');
    file.seekg(0);
    file.read(text.data(), static_cast<std::streamsize>(text.size()));

    const std::vector<uint8_t> sequence = sequence_of(text);
    print_all(sequence, 1);
    print_all(sequence, 2);
    for (const char* part : {"GGT", "GGTA", "GGTATT", "GGTATTTTAATT", "GGTATTTTAATTTATAGT"}) print_one(sequence, part);
}
