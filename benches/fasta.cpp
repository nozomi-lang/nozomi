#include <algorithm>
#include <array>
#include <cstdint>
#include <cstdio>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace std::string_view_literals;

constexpr size_t WIDTH = 60;
constexpr size_t N = 1000000;
constexpr std::string_view ALU = "GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGGGAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAGTTCGAGACCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAATACAAAAATTAGCCGGGCGTGGTGGCGCGCGCCTGTAATCCCAGCTACTCGGGAGGCTGAGGCAGGAGAATCGCTTGAACCCGGGAGGCGGAGGTTGCAGTGAGCCGAGATCGCGCCACTGCACTCCAGCCTGGGCGACAGAGCGAGACTCCGTCTCAAAAA";

using Chances = std::vector<std::pair<char, double>>;

// A letter, and how likely it or one before it is.
struct Letter {
    char letter;
    double limit;
};

static std::vector<Letter> letters(const Chances& all) {
    std::vector<Letter> out;
    double limit = 0.0;
    for (auto [letter, chance] : all) {
        limit += chance;
        out.push_back({letter, limit});
    }
    return out;
}

static double random(uint32_t& seed) {
    seed = (seed * 3877 + 29573) % 139968;
    return seed / 139968.0;
}

static char pick(const std::vector<Letter>& letters, double at) {
    for (const Letter& one : letters) {
        if (at < one.limit) return one.letter;
    }
    return letters.back().letter;
}

static void write(std::string_view text) {
    std::fwrite(text.data(), 1, text.size(), stdout);
}

// Writes a text again and again.
static void write_repeated(std::string_view text, size_t count) {
    std::string twice = std::string(text) + std::string(text);
    size_t at = 0;
    while (count > 0) {
        size_t size = std::min(count, WIDTH);
        write(std::string_view(twice).substr(at, size));
        write("\n");
        at = (at + size) % text.size();
        count -= size;
    }
}

static void write_random(const std::vector<Letter>& letters, size_t count, uint32_t& seed) {
    std::array<char, WIDTH + 1> line;
    while (count > 0) {
        size_t size = std::min(count, WIDTH);
        for (size_t i = 0; i < size; ++i) line[i] = pick(letters, random(seed));
        line[size] = '\n';
        write(std::string_view(line.data(), size + 1));
        count -= size;
    }
}

int main() {
    std::setvbuf(stdout, nullptr, _IOFBF, 1 << 16);
    const Chances codes = {{'a', 0.27}, {'c', 0.12}, {'g', 0.12}, {'t', 0.27}, {'B', 0.02},
                           {'D', 0.02}, {'H', 0.02}, {'K', 0.02}, {'M', 0.02}, {'N', 0.02},
                           {'R', 0.02}, {'S', 0.02}, {'V', 0.02}, {'W', 0.02}, {'Y', 0.02}};
    const Chances human = {
        {'a', 0.302954942668}, {'c', 0.1979883004921}, {'g', 0.1975473066391}, {'t', 0.3015094502008}};
    uint32_t seed = 42;

    write(">ONE Homo sapiens alu\n");
    write_repeated(ALU, N * 2);
    write(">TWO IUB ambiguity codes\n");
    write_random(letters(codes), N * 3, seed);
    write(">THREE Homo sapiens frequency\n");
    write_random(letters(human), N * 5, seed);
}
