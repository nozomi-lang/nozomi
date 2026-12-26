// Prints the lines of a file in the order of their bytes, as `sort` does.
#include <algorithm>
#include <compare>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <print>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using Lines = std::vector<std::string_view>;

std::string read(const char* path) {
    std::ifstream file(path, std::ios::binary);
    if (!file) throw std::runtime_error(std::string("can't read ") + path);
    std::string text(std::filesystem::file_size(path), '\0');
    file.read(text.data(), text.size());
    return text;
}

Lines split(std::string_view text) {
    if (text.ends_with('\n')) text.remove_suffix(1);
    Lines lines;
    for (size_t start = 0;;) {
        auto end = text.find('\n', start);
        lines.push_back(text.substr(start, end - start));
        if (end == text.npos) return lines;
        start = end + 1;
    }
}

// The number at the start of a line, digit by digit, so that a long one isn't rounded.
struct Number {
    bool is_negative = false;
    // How many digits are before the point.
    size_t size = 0;
    // Without zeros at both ends: `size` says which number it is.
    std::string digits;

    // A line without a number counts as 0.
    explicit Number(std::string_view line) {
        line.remove_prefix(std::min(line.find_first_not_of(" \t"), line.size()));
        bool has_point = false;
        if (line.starts_with('-')) is_negative = true, line.remove_prefix(1);
        for (char c : line) {
            if (c == '.' && !has_point) {
                has_point = true;
            } else if (c >= '0' && c <= '9') {
                if (c == '0' && digits.empty() && !has_point) continue;
                digits.push_back(c);
                size += !has_point;
            } else {
                break;
            }
        }
        while (digits.ends_with('0')) digits.pop_back();
        if (digits.empty()) is_negative = false;
    }

    bool operator==(const Number&) const = default;
    std::strong_ordering operator<=>(const Number& other) const {
        if (is_negative != other.is_negative) return other.is_negative <=> is_negative;
        auto order = std::tie(size, digits) <=> std::tie(other.size, other.digits);
        return is_negative ? 0 <=> order : order;
    }
};

// Lines with the same number are in the order of their bytes. If each number should be
// there only once, the first line that has it stays.
Lines in_order_of_numbers(const Lines& lines, bool unique) {
    using Row = std::pair<Number, std::string_view>;
    std::vector<Row> rows;
    rows.reserve(lines.size());
    for (auto line : lines) rows.emplace_back(Number(line), line);
    if (unique) {
        std::ranges::stable_sort(rows, {}, &Row::first);
        rows.erase(std::ranges::unique(rows, {}, &Row::first).begin(), rows.end());
    } else {
        std::ranges::sort(rows);
    }
    Lines sorted;
    for (auto& [_, line] : rows) sorted.push_back(line);
    return sorted;
}

int main(int count, char** args) {
    if (count < 2) return std::println(std::cerr, "usage: sort_lines [--reverse] [--unique] [--numeric] FILE"), 1;
    std::vector<std::string_view> options(args + 1, args + count - 1);
    auto has = [&](std::string_view name) { return std::ranges::contains(options, name); };
    auto text = read(args[count - 1]);
    if (text.empty()) return 0;
    auto lines = split(text);

    if (has("--numeric")) {
        lines = in_order_of_numbers(lines, has("--unique"));
    } else {
        std::ranges::sort(lines);
        if (has("--unique")) lines.erase(std::ranges::unique(lines).begin(), lines.end());
    }
    if (has("--reverse")) std::ranges::reverse(lines);

    std::string sorted;
    sorted.reserve(text.size() + 1);
    for (auto line : lines) sorted.append(line).push_back('\n');
    std::cout << sorted;
}
