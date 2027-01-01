// Prints the SHA-256 of a file, as `sha256sum` does.
#include <array>
#include <bit>
#include <cstdint>
#include <fstream>
#include <iostream>
#include <print>
#include <span>
#include <stdexcept>
#include <string>
#include <vector>

using State = std::array<uint32_t, 8>;
constexpr size_t BLOCK = 64;
// How much of the file it reads at a time, in whole blocks.
constexpr size_t PART = 1 << 20;

// The first 32 bits after the point of the cube roots of the first 64 primes.
constexpr std::array<uint32_t, 64> ROUNDS = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
};

// Mixes whole blocks into the state.
void mix(State& state, std::span<const uint8_t> blocks) {
    std::array<uint32_t, 64> words;
    for (size_t start = 0; start < blocks.size(); start += BLOCK) {
        for (size_t i = 0; i < 16; i++) {
            auto at = blocks.subspan(start + 4 * i, 4);
            words[i] = uint32_t(at[0]) << 24 | uint32_t(at[1]) << 16 | uint32_t(at[2]) << 8 | at[3];
        }
        for (size_t i = 16; i < 64; i++) {
            auto x = words[i - 15], y = words[i - 2];
            auto near = std::rotr(x, 7) ^ std::rotr(x, 18) ^ (x >> 3);
            auto far = std::rotr(y, 17) ^ std::rotr(y, 19) ^ (y >> 10);
            words[i] = words[i - 16] + near + words[i - 7] + far;
        }

        auto [a, b, c, d, e, f, g, h] = state;
        for (size_t i = 0; i < 64; i++) {
            auto choice = (e & f) ^ (~e & g);
            auto first = h + (std::rotr(e, 6) ^ std::rotr(e, 11) ^ std::rotr(e, 25)) + choice + ROUNDS[i] + words[i];
            auto most = (a & b) ^ (a & c) ^ (b & c);
            auto second = (std::rotr(a, 2) ^ std::rotr(a, 13) ^ std::rotr(a, 22)) + most;
            h = g, g = f, f = e, e = d + first;
            d = c, c = b, b = a, a = first + second;
        }
        State mixed = {a, b, c, d, e, f, g, h};
        for (size_t i = 0; i < 8; i++) state[i] += mixed[i];
    }
}

// What is left after the last whole block, a 1 bit, zeros, and the length in bits.
std::vector<uint8_t> ending(std::span<const uint8_t> left, uint64_t size) {
    std::vector<uint8_t> end(left.begin(), left.end());
    end.push_back(0x80);
    while (end.size() % BLOCK != BLOCK - 8) end.push_back(0);
    for (int shift = 56; shift >= 0; shift -= 8) end.push_back(uint8_t(size * 8 >> shift));
    return end;
}

State sha256(std::ifstream& file) {
    // The same for the square roots of the first 8 primes.
    State state = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
    std::vector<uint8_t> part(PART);
    uint64_t size = 0;
    while (true) {
        file.read(reinterpret_cast<char*>(part.data()), part.size());
        auto bytes = std::span<const uint8_t>(part).first(file.gcount());
        auto whole = bytes.size() / BLOCK * BLOCK;
        size += bytes.size();
        mix(state, bytes.first(whole));
        if (file) continue;
        mix(state, ending(bytes.subspan(whole), size));
        return state;
    }
}

int main(int count, char** args) {
    if (count != 2) return std::println(std::cerr, "usage: sum FILE"), 1;
    std::ifstream file(args[1], std::ios::binary);
    if (!file) throw std::runtime_error(std::string("can't read ") + args[1]);
    for (auto word : sha256(file)) std::print("{:08x}", word);
    std::println("  {}", args[1]);
}
