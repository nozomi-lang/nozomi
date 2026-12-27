// The order book of `src`, with the same structure, in C++.

#include <algorithm>
#include <array>
#include <bit>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iostream>
#include <iterator>
#include <optional>
#include <print>
#include <ranges>
#include <span>
#include <string>
#include <utility>
#include <variant>
#include <vector>

using u32 = std::uint32_t;
using u64 = std::uint64_t;

constexpr u32 PRICES = 262'144;
constexpr std::size_t MESSAGE = 16;

[[noreturn]] void stop(const std::string& why) {
    std::println(stderr, "error: {}", why);
    std::exit(1);
}

enum class Side : std::uint8_t { Buy, Sell };

constexpr Side other(Side side) {
    return side == Side::Buy ? Side::Sell : Side::Buy;
}

struct Limit { u32 number; Side side; u32 price; u32 quantity; };
struct Market { u32 number; Side side; u32 quantity; };
struct Cancel { u32 number; };
struct Change { u32 number; u32 price; u32 quantity; };
using Message = std::variant<Limit, Market, Cancel, Change>;

Message message_from(std::span<const char> bytes) {
    std::array<u32, 4> parts{};
    std::memcpy(parts.data(), bytes.data(), MESSAGE);
    auto [kind, number, price, quantity] = parts;
    if (price >= PRICES) stop("a price is too high");

    switch (kind) {
        case 0: return Limit{number, Side::Buy, price, quantity};
        case 1: return Limit{number, Side::Sell, price, quantity};
        case 2: return Market{number, Side::Buy, quantity};
        case 3: return Market{number, Side::Sell, quantity};
        case 4: return Cancel{number};
        case 5: return Change{number, price, quantity};
        default: stop("a message is wrong");
    }
}

std::vector<Message> read(const char* path) {
    std::ifstream file(path, std::ios::binary | std::ios::ate);
    if (!file) stop("the file can't be read");
    std::vector<char> bytes(static_cast<std::size_t>(file.tellg()));
    file.seekg(0).read(bytes.data(), static_cast<std::streamsize>(bytes.size()));
    if (bytes.size() % MESSAGE != 0) stop("the last message isn't whole");
    std::vector<Message> messages;
    messages.reserve(bytes.size() / MESSAGE);

    for (std::size_t at = 0; at < bytes.size(); at += MESSAGE) {
        messages.push_back(message_from(std::span(bytes).subspan(at, MESSAGE)));
    }

    return messages;
}

// A set of prices with three layers of bits.
class Prices {
    std::array<std::vector<u64>, 3> layers{std::vector<u64>(1), std::vector<u64>(64), std::vector<u64>(4096)};

public:
    void insert(u32 price) {
        for (auto& layer : layers | std::views::reverse) {
            layer[price / 64] |= u64{1} << (price % 64);
            price /= 64;
        }
    }

    void remove(u32 price) {
        for (auto& layer : layers | std::views::reverse) {
            u64& bits = layer[price / 64];
            bits &= ~(u64{1} << (price % 64));
            if (bits != 0) return;
            price /= 64;
        }
    }

    std::optional<u32> lowest() const {
        u32 at = 0;

        for (const auto& layer : layers) {
            u64 bits = layer[at];
            if (bits == 0) return std::nullopt;
            at = at * 64 + static_cast<u32>(std::countr_zero(bits));
        }

        return at;
    }

    std::optional<u32> highest() const {
        u32 at = 0;

        for (const auto& layer : layers) {
            u64 bits = layer[at];
            if (bits == 0) return std::nullopt;
            at = at * 64 + 63 - static_cast<u32>(std::countl_zero(bits));
        }

        return at;
    }
};

struct Trade { u32 maker; u32 taker; u32 price; u32 quantity; };

// The place of an order in `Orders`, plus one. 0 is none.
using Id = u32;

struct Order {
    u32 number;
    Side side;
    u32 price;
    u32 quantity;
    Id before;
    Id after;
};

// All orders that wait, and those that are gone, linked by `after`.
class Orders {
    std::vector<Order> all;
    Id free = 0;

public:
    Order& operator[](Id id) { return all[id - 1]; }

    Id keep(const Order& order) {
        if (free != 0) {
            Id id = free;
            free = (*this)[id].after;
            (*this)[id] = order;
            return id;
        }

        all.push_back(order);
        return static_cast<Id>(all.size());
    }

    void release(Id id) { (*this)[id].after = std::exchange(free, id); }
};

struct Queue { Id first = 0; Id last = 0; };

struct Half {
    std::vector<Queue> queues{PRICES};
    Prices prices;
};

class Book {
    Half buys, sells;
    Orders orders;
    // Where an order is, by its number.
    std::vector<Id> places;

    Half& half(Side side) { return side == Side::Buy ? buys : sells; }

    std::optional<u32> best(Side side) const {
        return side == Side::Buy ? buys.prices.highest() : sells.prices.lowest();
    }

    // Trades with the best orders of the other side, up to `limit`, and gives what is left.
    u32 trade(u32 number, Side side, u32 limit, u32 quantity, auto&& on_trade) {
        u32 left = quantity;

        while (left > 0) {
            auto price = best(other(side));
            if (!price || (side == Side::Buy ? *price > limit : *price < limit)) break;
            Id id = half(other(side)).queues[*price].first;
            Order& order = orders[id];
            u32 traded = std::min(left, order.quantity);
            left -= traded;
            order.quantity -= traded;
            on_trade(Trade{order.number, number, *price, traded});
            if (order.quantity == 0) remove(id);
        }

        return left;
    }

    void add(u32 number, Side side, u32 price, u32 quantity) {
        Half& mine = half(side);
        Queue& queue = mine.queues[price];
        Id last = queue.last;
        Id id = orders.keep(Order{number, side, price, quantity, last, 0});
        places[number] = id;
        queue.last = id;

        if (last != 0) {
            orders[last].after = id;
        } else {
            queue.first = id;
            mine.prices.insert(price);
        }
    }

    void remove(Id id) {
        auto [number, side, price, quantity, before, after] = orders[id];
        orders.release(id);
        places[number] = 0;
        Half& mine = half(side);
        Queue& queue = mine.queues[price];
        (before != 0 ? orders[before].after : queue.first) = after;
        (after != 0 ? orders[after].before : queue.last) = before;
        if (queue.first == 0) mine.prices.remove(price);
    }

    void handle(const Limit& order, auto&& on_trade) {
        if (places[order.number] != 0) return;
        u32 left = trade(order.number, order.side, order.price, order.quantity, on_trade);
        if (left > 0) add(order.number, order.side, order.price, left);
    }

    void handle(const Market& order, auto&& on_trade) {
        trade(order.number, order.side, order.side == Side::Buy ? UINT32_MAX : 0, order.quantity, on_trade);
    }

    void handle(const Cancel& cancel, auto&&) {
        if (Id id = places[cancel.number]; id != 0) remove(id);
    }

    void handle(const Change& change, auto&& on_trade) {
        Id id = places[change.number];
        if (id == 0) return;
        Order& order = orders[id];
        Side side = order.side;

        if (change.price == order.price && change.quantity <= order.quantity && change.quantity > 0) {
            order.quantity = change.quantity;
        } else {
            remove(id);
            handle(Limit{change.number, side, change.price, change.quantity}, on_trade);
        }
    }

public:
    explicit Book(std::size_t numbers) : places(numbers) {}

    void handle(const Message& message, auto&& on_trade) {
        std::visit([&](const auto& one) { handle(one, on_trade); }, message);
    }

    void clear() {
        for (std::size_t number = 0; number < places.size(); number++) {
            if (Id id = places[number]; id != 0) remove(id);
        }
    }
};

struct Checksum {
    u64 count = 0;
    u64 value = 0xcbf29ce484222325;

    void add(const Trade& trade) {
        count++;

        for (u32 part : {trade.maker, trade.taker, trade.price, trade.quantity}) {
            value = (value ^ part) * 0x100000001b3;
        }
    }

    bool operator==(const Checksum&) const = default;
};

void check(const Checksum& sum, const Checksum& expected) {
    if (sum != expected) stop("a day had other trades");
}

// How many times were how long.
class Times {
    std::vector<u32> counts = std::vector<u32>(65536);
    u64 total = 0;
    u64 slowest = 0;

    u64 size() const {
        u64 all = 0;
        for (u32 count : counts) all += count;
        return all;
    }

    u64 quantile(double part) const {
        auto left = static_cast<u64>(std::ceil(static_cast<double>(size()) * part));

        for (std::size_t nanos = 0; nanos < counts.size(); nanos++) {
            if (counts[nanos] >= left) return nanos;
            left -= counts[nanos];
        }

        return slowest;
    }

public:
    void add(u64 nanos) {
        counts[std::min<std::size_t>(nanos, counts.size() - 1)]++;
        total += nanos;
        slowest = std::max(slowest, nanos);
    }

    void print(const char* name) const {
        std::print("{}: {:.1f}", name, static_cast<double>(total) / static_cast<double>(size()));
        for (double part : {0.5, 0.99, 0.999, 0.9999}) std::print(" {}", quantile(part));
        std::println(" {}", slowest);
    }
};

class Clock {
    using Steady = std::chrono::steady_clock;
    Steady::time_point start = Steady::now();
    u64 last = 0;

public:
    u64 now() const {
        return static_cast<u64>(std::chrono::nanoseconds(Steady::now() - start).count());
    }

    u64 lap() {
        u64 at = now();
        return at - std::exchange(last, at);
    }
};

// The times of the same things on many days.
class Days {
    std::vector<u64> totals, slowest;
    u64 count = 0;
    Clock clock;

public:
    explicit Days(std::size_t things) : totals(things), slowest(things) {}

    void start() {
        count++;
        clock = Clock();
    }

    void add(std::size_t i) {
        u64 nanos = clock.lap();
        totals[i] += nanos;
        slowest[i] = std::max(slowest[i], nanos);
    }

    Times averages() const {
        Times times;
        for (std::size_t i = 0; i < totals.size(); i++) times.add((totals[i] - slowest[i]) / (count - 1));
        return times;
    }
};

using Messages = std::span<const Message>;

Checksum day(Book& book, Messages messages) {
    book.clear();
    Checksum sum;
    for (const Message& message : messages) book.handle(message, [&](const Trade& trade) { sum.add(trade); });
    return sum;
}

Times measured(Book& book, Messages messages, std::size_t batch, const Checksum& expected) {
    book.clear();
    Checksum sum;
    Times times;
    Clock clock;

    for (std::size_t at = 0; at < messages.size(); at += batch) {
        for (const Message& message : messages.subspan(at, std::min(batch, messages.size() - at))) {
            book.handle(message, [&](const Trade& trade) { sum.add(trade); });
        }

        times.add(clock.lap());
    }

    check(sum, expected);
    return times;
}

Times averages(Book& book, Messages messages, std::size_t count) {
    Checksum expected = day(book, messages);
    Days days(messages.size());

    for (std::size_t n = 0; n < count; n++) {
        book.clear();
        Checksum sum;
        days.start();

        for (std::size_t i = 0; i < messages.size(); i++) {
            book.handle(messages[i], [&](const Trade& trade) { sum.add(trade); });
            days.add(i);
        }

        check(sum, expected);
    }

    return days.averages();
}

Times only_clock(std::size_t messages, std::size_t count) {
    Days days(messages);

    for (std::size_t n = 0; n < count; n++) {
        days.start();
        for (std::size_t i = 0; i < messages; i++) days.add(i);
    }

    return days.averages();
}

int main(int count, char** words) {
    std::vector<std::string> args(words + 1, words + count);
    if (args.empty()) stop("name a file with messages");
    auto option = [&](const char* name, std::size_t otherwise) {
        auto at = std::ranges::find(args, name);
        return at == args.end() ? otherwise : std::stoull(at[1]);
    };
    std::vector<Message> messages = read(args[0].c_str());
    Book book(messages.size());

    if (std::ranges::contains(args, "--trades")) {
        for (const Message& message : messages) {
            book.handle(message, [](const Trade& trade) {
                std::println("{} {} {} {}", trade.maker, trade.taker, trade.price, trade.quantity);
            });
        }

        return 0;
    }

    Checksum expected = day(book, messages);
    Clock clock;
    Checksum sum = day(book, messages);
    u64 all = clock.lap();
    check(sum, expected);
    std::println("trades: {} {:016x}", sum.count, sum.value);
    std::println("all: {}", all);
    measured(book, messages, 1, expected).print("single");
    measured(book, messages, option("--batch", 64), expected).print("batch");
    Messages first = Messages(messages).first(std::min<std::size_t>(messages.size(), 1'000'000));
    std::size_t days = option("--days", 50);
    averages(book, first, days).print("average");
    only_clock(first.size(), days).print("clock");
}
