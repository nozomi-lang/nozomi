// Prints columns of a file, as `cut` does, or with `--total 5` adds up column 5 for each
// name in the other one, as people do with `awk`.
#include <algorithm>
#include <charconv>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <print>
#include <stdexcept>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

std::string read(const char* path) {
    std::ifstream file(path, std::ios::binary);
    if (!file) throw std::runtime_error(std::string("can't read ") + path);
    std::string text(std::filesystem::file_size(path), '\0');
    file.read(text.data(), text.size());
    return text;
}

// Calls `use` with each part, and how many were before it.
void each_part(std::string_view text, char separator, auto use) {
    for (size_t i = 0, start = 0;; i++) {
        auto end = text.find(separator, start);
        use(i, text.substr(start, end - start));
        if (end == text.npos) return;
        start = end + 1;
    }
}

// What isn't a number counts as 0.
double to_number(std::string_view text) {
    text.remove_prefix(std::min(text.find_first_not_of(" \t\r"), text.size()));
    if (text.starts_with('+')) text.remove_prefix(1);
    text = text.substr(0, text.find_last_not_of(" \t\r") + 1);
    double number = 0;
    auto [end, error] = std::from_chars(text.begin(), text.end(), number);
    return end == text.end() && error == std::errc() ? number : 0;
}

// A line without a separator is printed as it is.
void print_columns(std::string_view text, char separator, const std::vector<size_t>& wanted) {
    std::string kept;
    each_part(text, '\n', [&](size_t, std::string_view line) {
        size_t count = 0;
        if (!line.contains(separator)) kept += line;
        else each_part(line, separator, [&](size_t i, std::string_view field) {
            if (!std::ranges::contains(wanted, i + 1)) return;
            if (count++ > 0) kept += separator;
            kept += field;
        });
        kept += '\n';
    });
    std::cout << kept;
}

void print_totals(std::string_view text, char separator, size_t names, size_t amounts) {
    std::unordered_map<std::string_view, size_t> places;
    std::vector<std::pair<std::string_view, double>> totals;
    each_part(text, '\n', [&](size_t, std::string_view line) {
        std::string_view name;
        double amount = 0;
        each_part(line, separator, [&](size_t i, std::string_view field) {
            if (i + 1 == names) name = field;
            if (i + 1 == amounts) amount = to_number(field);
        });
        auto [place, is_new] = places.try_emplace(name, totals.size());
        if (is_new) totals.emplace_back(name, 0);
        totals[place->second].second += amount;
    });
    for (auto [name, total] : totals) std::println("{}{}{:.2f}", name, separator, total);
}

int main(int count, char** args) {
    if (count < 3) return std::println(std::cerr, "usage: columns [--separator C] [--total N] COLUMNS FILE"), 1;
    char separator = ',';
    size_t total = 0;
    for (int i = 1; i + 2 < count - 1; i += 2) {
        if (args[i] == std::string_view("--separator")) separator = args[i + 1][0];
        if (args[i] == std::string_view("--total")) total = std::stoul(args[i + 1]);
    }
    std::vector<size_t> wanted;
    each_part(args[count - 2], ',', [&](size_t, std::string_view n) { wanted.push_back(std::stoul(std::string(n))); });
    auto content = read(args[count - 1]);
    std::string_view text = content;
    if (text.empty()) return 0;
    if (text.ends_with('\n')) text.remove_suffix(1);
    total > 0 ? print_totals(text, separator, wanted[0], total) : print_columns(text, separator, wanted);
}
