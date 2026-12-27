#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <vector>

struct Orders {
    // In cents.
    std::vector<int32_t> prices;
    // Below zero for those that came back.
    std::vector<int32_t> units;
};

int32_t random(uint32_t& seed, uint32_t most) {
    seed = (seed * 3877 + 29573) % 139968;
    return static_cast<int32_t>(seed % most);
}

Orders make_orders(size_t count) {
    uint32_t seed = 42;
    Orders orders;
    for (size_t i = 0; i < count; ++i) {
        orders.prices.push_back(random(seed, 20000) + 1);
        orders.units.push_back(random(seed, 12) - 2);
    }
    return orders;
}

// What all orders are worth.
int64_t revenue(const Orders& orders) {
    int64_t total = 0;
    for (size_t i = 0; i < orders.prices.size(); ++i) total += int64_t{orders.prices[i]} * orders.units[i];
    return total;
}

// How many orders have a price of at least `limit`.
uint32_t count_from(const std::vector<int32_t>& prices, int32_t limit) {
    uint32_t count = 0;
    for (int32_t price : prices) {
        if (price >= limit) ++count;
    }
    return count;
}

int64_t total_from(const std::vector<int32_t>& prices, int32_t limit) {
    int64_t total = 0;
    for (int32_t price : prices) {
        if (price >= limit) total += price;
    }
    return total;
}

int32_t total_units(const std::vector<int32_t>& units) {
    int32_t total = 0;
    for (int32_t one : units) total += one;
    return total;
}

int main() {
    Orders orders = make_orders(1'000'000);
    std::printf("%d units for %lld\n", total_units(orders.units), static_cast<long long>(revenue(orders)));
    for (int32_t step = 0; step < 100; ++step) {
        int32_t limit = step * 200;
        std::printf("from %d: %u orders, %lld\n", limit, count_from(orders.prices, limit),
                    static_cast<long long>(total_from(orders.prices, limit)));
    }
}
