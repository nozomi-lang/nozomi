#include <charconv>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

int main() {
    constexpr uint32_t HALF = 500000;
    std::vector<double> numbers;
    uint64_t random = 157;
    for (uint32_t i = 0; i < HALF * 2; ++i) {
        random = random * 6364136223846793005ULL + 1442695040888963407ULL;
        double size = i < HALF ? static_cast<double>(10000001 + (random >> 20) % 1790000000) / 10000000.0
                               : static_cast<double>(35184372088833 + (random >> 11) % 8972000000000000) / 35184372088832.0;
        numbers.push_back(i % 2 == 0 ? -size : size);
    }

    std::string text;
    char one[32];
    for (double number : numbers) {
        text.append(one, std::to_chars(one, one + sizeof one, number).ptr);
        text.push_back('\n');
    }
    text.push_back('\n');
    std::fwrite(text.data(), 1, text.size(), stdout);
}
