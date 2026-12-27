// `benches/json_files.nz` with simdjson and yyjson. Both make a whole tree.
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <string_view>

#include "simdjson.h"
#include "yyjson.h"

using namespace simdjson;

struct Sum {
    uint64_t values = 0;
    int64_t numbers = 0;
    uint64_t bytes = 0;

    void text(std::string_view text) {
        for (unsigned char byte : text) bytes += byte;
    }

    void number(double n) {
        int64_t whole = std::fabs(n) < 512.0 ? int64_t(n * 9007199254740992.0) : int64_t(n);
        numbers = int64_t(uint64_t(numbers) + uint64_t(whole));
    }

    void show() const {
        printf("%llu %lld %llu\n", (unsigned long long)values, (long long)numbers, (unsigned long long)bytes);
    }

    void add(dom::element value) {
        values++;
        switch (value.type()) {
            case dom::element_type::NULL_VALUE: break;
            case dom::element_type::BOOL: bytes += bool(value); break;
            case dom::element_type::STRING: text(std::string_view(value)); break;
            case dom::element_type::ARRAY:
                for (dom::element item : dom::array(value)) add(item);
                break;
            case dom::element_type::OBJECT:
                for (auto [name, field] : dom::object(value)) {
                    text(name);
                    add(field);
                }
                break;
            default: number(value.get_double().value());
        }
    }

    void add(yyjson_val *value) {
        values++;
        if (yyjson_is_bool(value)) {
            bytes += yyjson_get_bool(value);
        } else if (yyjson_is_num(value)) {
            number(yyjson_get_num(value));
        } else if (yyjson_is_str(value)) {
            text({yyjson_get_str(value), yyjson_get_len(value)});
        } else if (yyjson_is_arr(value)) {
            size_t i, max;
            yyjson_val *item;
            yyjson_arr_foreach(value, i, max, item) add(item);
        } else if (yyjson_is_obj(value)) {
            size_t i, max;
            yyjson_val *name, *field;
            yyjson_obj_foreach(value, i, max, name, field) {
                text({yyjson_get_str(name), yyjson_get_len(name)});
                add(field);
            }
        }
    }
};

static void show(dom::element value) {
    Sum sum;
    sum.add(value);
    sum.show();
}

// Each round makes a new parser, as the others make new values.
extern "C" void json_files_simdjson(const char *text, size_t size, uint32_t rounds) {
    std::string json;
    for (uint32_t round = 1; round <= rounds; round++) {
        dom::parser parser;
        dom::element value = parser.parse(text, size);
        json = minify(value);
        if (round == rounds) show(value);
    }
    dom::parser parser;
    show(parser.parse(json));
}

static void show(yyjson_doc *doc) {
    Sum sum;
    sum.add(yyjson_doc_get_root(doc));
    sum.show();
}

extern "C" void json_files_yyjson(const char *text, size_t size, uint32_t rounds) {
    char *json = nullptr;
    size_t written = 0;
    for (uint32_t round = 1; round <= rounds; round++) {
        yyjson_doc *doc = yyjson_read(text, size, 0);
        free(json);
        json = yyjson_write(doc, 0, &written);
        if (round == rounds) show(doc);
        yyjson_doc_free(doc);
    }
    yyjson_doc *doc = yyjson_read(json, written, 0);
    show(doc);
    yyjson_doc_free(doc);
    free(json);
}
