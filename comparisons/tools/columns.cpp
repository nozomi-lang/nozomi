// Prints columns of a file, as `cut` does, or with `--total 5` adds up column 5 for each
// name in the other one, as people do with `awk`.
#include <algorithm>
#include <charconv>
#include <deque>
#include <fstream>
#include <iostream>
#include <print>
#include <stdexcept>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

// How much of the file it reads at a time.
constexpr size_t PART = 1 << 17;

// Calls `use` with the lines of the file: as many as a part has, and the rest of the last one.
void each_text(std::ifstream& file, auto use) {
    std::string text, rest;
    while (file) {
        text.resize(PART);
        file.read(text.data(), text.size());
        text.resize(file.gcount());
        if (std::getline(file, rest)) text += rest;
        else if (text.ends_with('\n')) text.pop_back();
        else if (text.empty()) return;
        use(std::string_view(text));
    }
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
void print_columns(std::ifstream& file, char separator, const std::vector<size_t>& wanted) {
    std::string kept;
    each_text(file, [&](std::string_view text) {
        kept.clear();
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
    });
}

void print_totals(std::ifstream& file, char separator, size_t names, size_t amounts) {
    // A deque leaves its items where they are, so the names and places stay right.
    std::deque<std::pair<std::string, double>> totals;
    std::unordered_map<std::string_view, double*> places;
    each_text(file, [&](std::string_view text) {
        each_part(text, '\n', [&](size_t, std::string_view line) {
            std::string_view name;
            double amount = 0;
            each_part(line, separator, [&](size_t i, std::string_view field) {
                if (i + 1 == names) name = field;
                if (i + 1 == amounts) amount = to_number(field);
            });
            auto place = places.find(name);
            if (place == places.end()) {
                auto& total = totals.emplace_back(name, 0);
                place = places.emplace(total.first, &total.second).first;
            }
            *place->second += amount;
        });
    });
    for (auto& [name, total] : totals) std::println("{}{}{:.2f}", name, separator, total);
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
    std::ifstream file(args[count - 1], std::ios::binary);
    if (!file) throw std::runtime_error(std::string("can't read ") + args[count - 1]);
    total > 0 ? print_totals(file, separator, wanted[0], total) : print_columns(file, separator, wanted);
}
