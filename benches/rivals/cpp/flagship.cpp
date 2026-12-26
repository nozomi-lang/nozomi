// Flagship benchmark rivals in C++: simdjson NDJSON filter, binary compression
// + Adler-32/polynomial hashing, and a flat dependency-graph arena.
#include <simdjson.h>

#include <algorithm>
#include <charconv>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <limits>
#include <string>
#include <string_view>
#include <vector>

namespace {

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

inline void append_u64(std::string& dst, uint64_t val) {
    char buf[24];
    auto [ptr, ec] = std::to_chars(buf, buf + sizeof(buf), val);
    (void)ec;
    dst.append(buf, static_cast<size_t>(ptr - buf));
}

}  // namespace

extern "C" {

void flagship_json_filter_simdjson(const char* path) {
    simdjson::ondemand::parser parser;
    simdjson::padded_string json;
    if (simdjson::padded_string::load(path).get(json)) std::abort();
    simdjson::ondemand::document_stream docs;
    if (parser.iterate_many(json).get(docs)) std::abort();

    std::string out;
    out.reserve(1 << 16);
    for (auto doc_res : docs) {
        simdjson::ondemand::document_reference doc;
        if (doc_res.get(doc)) std::abort();
        uint64_t id = 0;
        std::string_view service;
        std::string_view level;
        uint64_t latency = 0;
        if (doc["id"].get_uint64().get(id)) continue;
        if (doc["service"].get_string().get(service)) continue;
        if (doc["level"].get_string().get(level)) continue;
        if (level != "error") continue;
        if (doc["latency_ms"].get_uint64().get(latency)) continue;
        if (latency < 250) continue;
        append_u64(out, id);
        out.push_back(' ');
        out.append(service.data(), service.size());
        out.push_back(' ');
        append_u64(out, latency);
        out.push_back('\n');
    }
    std::fwrite(out.data(), 1, out.size(), stdout);
}

void flagship_binary_hash_cpp(const char* path) {
    std::ifstream in(path, std::ios::binary | std::ios::ate);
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

void flagship_graph_arena_cpp() {
    constexpr uint32_t NONE = std::numeric_limits<uint32_t>::max();
    constexpr size_t COUNT = 300000;
    constexpr uint64_t MODULUS = 1000000007ULL;

    struct Node {
        uint32_t weight;
        size_t label;
        uint32_t dep1;
        uint32_t dep2;
        uint32_t dep3;
    };

    std::vector<Node> nodes;
    nodes.reserve(COUNT);
    std::string label_bytes_buf;
    label_bytes_buf.reserve(COUNT * 24);
    std::vector<uint32_t> label_starts;
    label_starts.reserve(COUNT + 1);
    label_starts.push_back(0);

    uint64_t state = 12607;
    for (size_t i = 0; i < COUNT; ++i) {
        state = state * 6364136223846793005ULL + 1442695040888963407ULL;
        uint64_t pkg = (state >> 20) % 32;
        uint64_t mod = (state >> 28) % 64;
        size_t label = label_starts.size() - 1;
        label_bytes_buf.append("pkg_", 4);
        append_u64(label_bytes_buf, pkg);
        label_bytes_buf.append("/mod_", 5);
        append_u64(label_bytes_buf, mod);
        label_bytes_buf.append("/sym_", 5);
        append_u64(label_bytes_buf, i);
        label_starts.push_back(static_cast<uint32_t>(label_bytes_buf.size()));

        uint32_t weight = static_cast<uint32_t>(((state >> 36) % 997) + 1);
        uint32_t dep1 = NONE, dep2 = NONE, dep3 = NONE;
        if (i > 0) {
            size_t window = std::min<size_t>(i, 512);
            size_t base = i - window;
            dep1 = static_cast<uint32_t>(base + (static_cast<size_t>(state >> 16) % window));
            if (i > 2) dep2 = static_cast<uint32_t>(base + (static_cast<size_t>(state >> 29) % window));
            if (i > 8 && state % 3 == 0) {
                dep3 = static_cast<uint32_t>(base + (static_cast<size_t>(state >> 42) % window));
            }
        }
        nodes.push_back(Node{weight, label, dep1, dep2, dep3});
    }

    std::vector<uint64_t> costs;
    costs.reserve(COUNT);
    std::vector<uint32_t> depths;
    depths.reserve(COUNT);
    uint64_t total_cost = 0;
    uint32_t max_depth = 0;

    for (size_t i = 0; i < COUNT; ++i) {
        const Node& node = nodes[i];
        uint64_t cost = node.weight;
        uint32_t depth = 1;
        uint32_t deps[3] = {node.dep1, node.dep2, node.dep3};
        for (uint32_t dep : deps) {
            if (dep != NONE) {
                size_t idx = nodes[dep].label;
                cost = (cost + costs[idx]) % MODULUS;
                uint32_t d = depths[idx] + 1;
                if (d > depth) depth = d;
            }
        }
        costs.push_back(cost);
        depths.push_back(depth);
        total_cost = (total_cost + cost) % MODULUS;
        if (depth > max_depth) max_depth = depth;
    }

    uint64_t total_label_bytes = 0;
    uint64_t pkg7_count = 0;
    for (const Node& node : nodes) {
        uint32_t from = label_starts[node.label];
        uint32_t to = label_starts[node.label + 1];
        std::string_view name(label_bytes_buf.data() + from, to - from);
        total_label_bytes += name.size();
        if (name.starts_with("pkg_7/")) ++pkg7_count;
    }

    std::printf("%zu %llu %u %llu %llu\n", nodes.size(), static_cast<unsigned long long>(total_cost), max_depth,
                static_cast<unsigned long long>(total_label_bytes), static_cast<unsigned long long>(pkg7_count));
}

}  // extern "C"
