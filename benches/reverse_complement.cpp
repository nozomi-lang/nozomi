#include <algorithm>
#include <array>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <string>
#include <string_view>

constexpr size_t WIDTH = 60;

using Complements = std::array<char, 256>;

// The letter on the other strand, for every byte. All others stay as they are.
static Complements complements_of_all() {
    Complements out;
    for (size_t byte = 0; byte < 256; ++byte) out[byte] = static_cast<char>(byte);
    constexpr std::string_view from = "ACGTUMRWSYKVHDBN", to = "TGCAAKYWSRMBDHVN";
    for (size_t i = 0; i < from.size(); ++i) {
        out[static_cast<uint8_t>(from[i])] = to[i];
        out[static_cast<uint8_t>(from[i]) + 32] = to[i];
    }
    return out;
}

static void write_turned(std::string& out, const std::string& sequence, const Complements& complements) {
    for (size_t left = sequence.size(); left > 0;) {
        size_t size = std::min(left, WIDTH);
        size_t start = out.size();
        out.resize(start + size + 1);
        char* to = out.data() + start;
        const char* end = sequence.data() + left;
        for (size_t i = 0; i < size; ++i) to[i] = complements[static_cast<uint8_t>(end[-1 - static_cast<ptrdiff_t>(i)])];
        to[size] = '\n';
        left -= size;
    }
}

int main(int argc, char** argv) {
    if (argc < 2) return 1;
    std::ifstream file(argv[1], std::ios::binary | std::ios::ate);
    if (!file) return 1;
    std::string text(static_cast<size_t>(file.tellg()), '\0');
    file.seekg(0);
    file.read(text.data(), static_cast<std::streamsize>(text.size()));

    const Complements complements = complements_of_all();
    std::string out, sequence;
    for (std::string_view rest = text; !rest.empty();) {
        std::string_view line = rest.substr(0, rest.find('\n'));
        rest.remove_prefix(std::min(rest.size(), line.size() + 1));
        if (line.starts_with('>')) {
            write_turned(out, sequence, complements);
            sequence.clear();
            out.append(line);
            out.push_back('\n');
        } else {
            sequence.append(line);
        }
    }
    write_turned(out, sequence, complements);
    std::fwrite(out.data(), 1, out.size(), stdout);
}
