// `benches/json.nz` and `benches/json_write.nz` with simdjson.
#include <cstdint>
#include <cstdio>
#include <string>

#include "simdjson.h"

using namespace simdjson;

static void print(size_t size, const std::string &json) {
    uint64_t sum = 0;
    for (unsigned char byte : json) sum = sum * 31 + byte;
    printf("%zu %zu %llu\n", size, json.size(), (unsigned long long)sum);
}

// Each round makes a new parser, as the others make new values.
extern "C" void json_read(const char *text, size_t size) {
    std::string json;
    for (int round = 0; round < 40; round++) {
        dom::parser parser;
        dom::element value = parser.parse(text, size);
        if (round == 39) json = minify(value);
    }
    print(size, json);
}

extern "C" void json_write(const char *text, size_t size) {
    dom::parser parser;
    dom::element value = parser.parse(text, size);
    std::string json;
    for (int round = 0; round < 100; round++) json = minify(value);
    print(size, json);
}
