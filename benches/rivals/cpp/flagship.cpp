// `benches/json_filter.nz` with simdjson.
#include <simdjson.h>

#include <charconv>
#include <cstdint>
#include <cstdio>
#include <string>
#include <string_view>

namespace {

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

}  // extern "C"
