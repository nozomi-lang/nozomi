
def make_orders(count):
    """The prices in cents, and the units, below zero for those that came back."""
    seed = 42
    prices, units = [], []
    for _ in range(count):
        seed = (seed * 3877 + 29573) % 139968
        prices.append(seed % 20000 + 1)
        seed = (seed * 3877 + 29573) % 139968
        units.append(seed % 12 - 2)
    return prices, units


def revenue(prices, units):
    """What all orders are worth."""
    return sum([price * one for price, one in zip(prices, units)])


def count_from(prices, limit):
    """How many orders have a price of at least `limit`."""
    count = 0
    for price in prices:
        if price >= limit:
            count += 1
    return count


def total_from(prices, limit):
    return sum([price for price in prices if price >= limit])


def main():
    prices, units = make_orders(1_000_000)
    print(f"{sum(units)} units for {revenue(prices, units)}")
    for step in range(100):
        limit = step * 200
        print(f"from {limit}: {count_from(prices, limit)} orders, {total_from(prices, limit)}")


main()
