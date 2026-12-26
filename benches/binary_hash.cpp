#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <vector>

uint32_t adler32(const uint8_t* data, size_t len) {
    uint32_t s1 = 1;
    uint32_t s2 = 0;
    size_t i = 0;
    while (i < len) {
        size_t chunk_end = std::min(i + 5552, len);
        while (i < chunk_end) {
            s1 += data[i];
            s2 += s1;
            ++i;
        }
        s1 %= 65521;
        s2 %= 65521;
    }
    return (s2 << 16) | s1;
}

uint64_t poly_hash(const uint8_t* data, size_t len) {
    uint64_t h1 = 17;
    uint64_t h2 = 31;
    constexpr uint64_t MOD = 2147483647ULL;
    for (int round = 0; round < 3; ++round) {
        for (size_t i = 0; i < len; ++i) {
            uint64_t x = data[i];
            h1 = (h1 * 131 + x + 1) % MOD;
            h2 = (h2 * 257 + h1 + x) % MOD;
        }
    }
    return h1 ^ (h2 << 32);
}

std::vector<uint8_t> compress_rle(const std::vector<uint8_t>& bytes) {
    std::vector<uint8_t> out;
    const size_t len = bytes.size();
    size_t i = 0;
    while (i < len) {
        uint8_t b = bytes[i];
        size_t run = 1;
        while (i + run < len && run < 130 && bytes[i + run] == b) ++run;
        if (run >= 4) {
            out.push_back(static_cast<uint8_t>(128 + (run - 3)));
            out.push_back(b);
            i += run;
        } else {
            size_t start = i;
            size_t lit = 0;
            while (i < len && lit < 127) {
                if (i + 3 < len && bytes[i] == bytes[i + 1] && bytes[i] == bytes[i + 2] && bytes[i] == bytes[i + 3]) {
                    break;
                }
                ++i;
                ++lit;
            }
            out.push_back(static_cast<uint8_t>(lit - 1));
            out.insert(out.end(), bytes.begin() + start, bytes.begin() + start + lit);
        }
    }
    return out;
}

int main(int, char** args) {
    std::ifstream in(args[1], std::ios::binary | std::ios::ate);
    if (!in) std::abort();
    auto size = in.tellg();
    in.seekg(0);
    std::vector<uint8_t> bytes(static_cast<size_t>(size));
    in.read(reinterpret_cast<char*>(bytes.data()), size);

    uint32_t raw_sum = adler32(bytes.data(), bytes.size());
    uint64_t rolled = poly_hash(bytes.data(), bytes.size());
    auto compressed = compress_rle(bytes);
    uint32_t comp_sum = adler32(compressed.data(), compressed.size());
    std::printf("%zu %08x %016llx %zu %08x\n", bytes.size(), raw_sum, static_cast<unsigned long long>(rolled),
                compressed.size(), comp_sum);
}
