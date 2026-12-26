#include <algorithm>
#include <charconv>
#include <cstdint>
#include <cstdio>
#include <limits>
#include <string>
#include <string_view>
#include <vector>

inline void append_u64(std::string& dst, uint64_t val) {
    char buf[24];
    auto [ptr, ec] = std::to_chars(buf, buf + sizeof(buf), val);
    (void)ec;
    dst.append(buf, static_cast<size_t>(ptr - buf));
}

int main() {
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
