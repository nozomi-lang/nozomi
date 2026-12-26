#include <cstdint>
#include <cstdio>
#include <list>

int main() {
    uint64_t state = 42, sum = 0;
    std::list<uint64_t> items;
    for (int i = 0; i < 1000000; i++) {
        state = state * 6364136223846793005u + 1442695040888963407u;
        items.push_back(state >> 40);
    }
    for (uint64_t round = 2; round < 7; round++) {
        for (auto at = items.begin(); at != items.end();) {
            uint64_t n = *at;
            if (n % 7 == round) {
                at = items.erase(at);
                continue;
            }
            if (n % 11 == round) items.insert(at, n / 2);
            ++at;
        }
        for (uint64_t n : items) sum += n * round;
    }
    printf("%zu %llu\n", items.size(), (unsigned long long)sum);
}
