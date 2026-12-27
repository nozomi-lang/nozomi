// The same as timed.nz, with a library: libdeflate, or zlib if ZLIB is defined.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#ifdef ZLIB
#include <zlib.h>
#else
#include <libdeflate.h>
#endif

static void must(int is_good, const char *what) {
    if (!is_good) {
        fprintf(stderr, "failed: %s\n", what);
        exit(1);
    }
}

// Both get the whole input at once, and the size of the result from the end of the file.
static void decompress(const uint8_t *in, size_t in_size, uint8_t *out, size_t size) {
#ifdef ZLIB
    z_stream stream = {.next_in = (uint8_t *)in, .avail_in = in_size, .next_out = out, .avail_out = size};
    must(inflateInit2(&stream, 15 + 16) == Z_OK, "inflateInit2");
    must(inflate(&stream, Z_FINISH) == Z_STREAM_END && stream.total_out == size, "inflate");
    inflateEnd(&stream);
#else
    struct libdeflate_decompressor *tool = libdeflate_alloc_decompressor();
    must(libdeflate_gzip_decompress(tool, in, in_size, out, size, NULL) == LIBDEFLATE_SUCCESS, "decompress");
    libdeflate_free_decompressor(tool);
#endif
}

// Compresses into gzip, and gives the size.
static size_t compress_all(const uint8_t *in, size_t in_size, uint8_t **out, int level) {
#ifdef ZLIB
    z_stream stream = {.next_in = (uint8_t *)in, .avail_in = in_size};
    must(deflateInit2(&stream, level, Z_DEFLATED, 15 + 16, 8, Z_DEFAULT_STRATEGY) == Z_OK, "deflateInit2");
    size_t room = deflateBound(&stream, in_size);
    *out = malloc(room);
    stream.next_out = *out;
    stream.avail_out = room;
    must(deflate(&stream, Z_FINISH) == Z_STREAM_END, "deflate");
    deflateEnd(&stream);
    return stream.total_out;
#else
    struct libdeflate_compressor *tool = libdeflate_alloc_compressor(level);
    size_t room = libdeflate_gzip_compress_bound(tool, in_size);
    *out = malloc(room);
    size_t size = libdeflate_gzip_compress(tool, in, in_size, *out, room);
    must(size > 0, "compress");
    libdeflate_free_compressor(tool);
    return size;
#endif
}

static uint32_t checksum(const uint8_t *bytes, size_t size) {
#ifdef ZLIB
    return crc32(0, bytes, size);
#else
    return libdeflate_crc32(0, bytes, size);
#endif
}

static uint64_t now(void) {
    struct timespec at;
    clock_gettime(CLOCK_MONOTONIC, &at);
    return at.tv_sec * 1000000000ull + at.tv_nsec;
}

int main(int count, char **args) {
    must(count == 5, "usage: timed FILE ROUNDS LEVEL OUT");
    FILE *file = fopen(args[1], "rb");
    must(file != NULL, "open");
    fseek(file, 0, SEEK_END);
    size_t in_size = ftell(file);
    rewind(file);
    uint8_t *in = malloc(in_size);
    must(fread(in, 1, in_size, file) == in_size, "read");
    int level = atoi(args[3]);
    const uint8_t *end = in + in_size - 4;
    size_t size = end[0] | end[1] << 8 | end[2] << 16 | (size_t)end[3] << 24;

    int rounds = atoi(args[2]);
    uint64_t *times = calloc(rounds, sizeof *times);
    uint32_t result = 0;
    for (int i = 0; i < rounds; i++) {
        uint64_t start = now();
        uint8_t *out;
        if (level > 0) {
            size = compress_all(in, in_size, &out, level);
        } else {
            out = malloc(size);
            decompress(in, in_size, out, size);
        }
        times[i] = now() - start;
        result = checksum(out, size);
        if (level > 0 && i == 0) {
            FILE *to = fopen(args[4], "wb");
            must(to != NULL && fwrite(out, 1, size, to) == size && fclose(to) == 0, "write");
        }
        free(out);
    }

    printf("%zu %u\n", size, result);
    for (int i = 0; i < rounds; i++) printf("%llu\n", (unsigned long long)times[i]);
}
