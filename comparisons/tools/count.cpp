// Counts the lines, words and bytes of a file, as `wc` does.
#include <algorithm>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <print>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

std::string read(const char* path) {
    std::ifstream file(path, std::ios::binary);
    if (!file) throw std::runtime_error(std::string("can't read ") + path);
    std::string text(std::filesystem::file_size(path), '\0');
    file.read(text.data(), text.size());
    return text;
}

// A word starts at each byte that isn't a space and comes after one that is.
size_t count_words(std::string_view text) {
    size_t count = 0;
    bool after_space = true;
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
    auto text = read(path);

    if (wants("--lines")) std::print(" {:>7}", std::ranges::count(text, '\n'));
    if (wants("--words")) std::print(" {:>7}", count_words(text));
    if (wants("--bytes")) std::print(" {:>7}", text.size());
    std::println(" {}", path);
}
