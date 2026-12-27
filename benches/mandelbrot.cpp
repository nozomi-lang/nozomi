#include <algorithm>
#include <array>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <limits>
#include <thread>
#include <vector>

using Eight = std::array<double, 8>;

// Eight points next to each other, with a bit for each that is in the set.
static uint8_t points(const Eight& x, double y) {
    Eight real{}, imaginary{}, real_square{}, imaginary_square{};

    for (int step = 0; step < 50; ++step) {
        bool any = false;
        for (size_t i = 0; i < 8; ++i) {
            imaginary[i] = (real[i] + real[i]) * imaginary[i] + y;
            real[i] = real_square[i] - imaginary_square[i] + x[i];
            real_square[i] = real[i] * real[i];
            imaginary_square[i] = imaginary[i] * imaginary[i];
            any |= real_square[i] + imaginary_square[i] < 4.0;
        }
        if (!any) return 0;
    }

    uint8_t bits = 0;
    for (size_t i = 0; i < 8; ++i) {
        bits = static_cast<uint8_t>(bits << 1 | (real_square[i] + imaginary_square[i] < 4.0));
    }
    return bits;
}

int main() {
    constexpr size_t SIZE = 4000, WIDTH = SIZE / 8;
    std::vector<double> places(SIZE);
    for (size_t i = 0; i < SIZE; ++i) places[i] = 2.0 * static_cast<double>(i) / SIZE;

    std::vector<uint8_t> image(SIZE * WIDTH);
    std::atomic<size_t> next = 0;
    std::vector<std::thread> threads(std::max(1u, std::thread::hardware_concurrency()));
    for (std::thread& thread : threads) {
        thread = std::thread([&] {
            for (size_t y; (y = next.fetch_add(1, std::memory_order_relaxed)) < SIZE;) {
                for (size_t at = 0; at < WIDTH; ++at) {
                    Eight x;
                    for (size_t i = 0; i < 8; ++i) x[i] = places[at * 8 + i] - 1.5;
                    image[y * WIDTH + at] = points(x, places[y] - 1.0);
                }
            }
        });
    }
    for (std::thread& thread : threads) thread.join();

    std::printf("P4\n%zu %zu\n", SIZE, SIZE);
    std::fwrite(image.data(), 1, image.size(), stdout);
}
