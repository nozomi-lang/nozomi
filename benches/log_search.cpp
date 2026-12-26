#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <string>
#include <string_view>

std::string read(const char* path) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
    if (!in) std::abort();
    std::string text(static_cast<size_t>(in.tellg()), '\0');
    in.seekg(0);
    in.read(text.data(), static_cast<std::streamsize>(text.size()));
    return text;
}

int main(int, char** args) {
    std::string file = read(args[1]);
    std::string_view text = file;

    while (!text.empty()) {
        size_t end = std::min(text.find('\n'), text.size());
        std::string_view line = text.substr(0, end);
        text.remove_prefix(std::min(end + 1, text.size()));

        if (line.find("ERROR: upstream timeout") != line.npos) {
            std::fwrite(line.data(), 1, line.size(), stdout);
            std::putchar('\n');
        }
    }
}
