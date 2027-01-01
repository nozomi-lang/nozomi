// Counts the lines, words and bytes of a file, as `wc` does.
#include <algorithm>
#include <fstream>
#include <iostream>
#include <print>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

// How much of the file it reads at a time.
constexpr size_t PART = 1 << 17;

// A word starts at each byte that isn't a space and comes after one that is, also if that was
// the last one of the part before.
size_t count_words(std::string_view text, bool& after_space) {
    size_t count = 0;
    for (char byte : text) {
        bool is_space = byte == ' ' || (byte >= '\t' && byte <= '\r');
        if (after_space && !is_space) count++;
        after_space = is_space;
    }
    return count;
}

int main(int count, char** args) {
    if (count < 2) return std::println(std::cerr, "usage: count [--lines] [--words] [--bytes] FILE"), 1;
    std::vector<std::string_view> options(args + 1, args + count - 1);
    auto wants = [&](std::string_view name) { return options.empty() || std::ranges::contains(options, name); };
    auto path = args[count - 1];
    std::ifstream file(path, std::ios::binary);
    if (!file) throw std::runtime_error(std::string("can't read ") + path);

    std::string part(PART, '\0');
    size_t lines = 0, words = 0, bytes = 0;
    bool after_space = true;
    while (file) {
        file.read(part.data(), part.size());
        std::string_view text(part.data(), file.gcount());
        if (wants("--lines")) lines += std::ranges::count(text, '\n');
        if (wants("--words")) words += count_words(text, after_space);
        bytes += text.size();
    }

    if (wants("--lines")) std::print(" {:>7}", lines);
    if (wants("--words")) std::print(" {:>7}", words);
    if (wants("--bytes")) std::print(" {:>7}", bytes);
    std::println(" {}", path);
}
