struct Orders {
    /// In cents.
    prices: Vec<i32>,
    /// Below zero for those that came back.
    units: Vec<i32>,
}

fn random(seed: &mut u32, most: u32) -> i32 {
    *seed = (*seed * 3877 + 29573) % 139968;
    (*seed % most) as i32
}

fn make_orders(count: usize) -> Orders {
    let mut seed = 42;
    let mut orders = Orders { prices: Vec::new(), units: Vec::new() };

    for _ in 0..count {
        orders.prices.push(random(&mut seed, 20000) + 1);
        orders.units.push(random(&mut seed, 12) - 2);
    }

    orders
}

/// What all orders are worth.
fn revenue(orders: &Orders) -> i64 {
    orders.prices.iter().zip(&orders.units).map(|(price, units)| i64::from(*price) * i64::from(*units)).sum()
}

/// How many orders have a price of at least `limit`.
fn count_from(prices: &[i32], limit: i32) -> u32 {
    let mut count = 0;

    for price in prices {
        if *price >= limit {
            count += 1;
        }
    }

    count
}

fn total_from(prices: &[i32], limit: i32) -> i64 {
    prices.iter().filter(|price| **price >= limit).map(|price| i64::from(*price)).sum()
}

fn total_units(units: &[i32]) -> i32 {
    units.iter().sum()
}

fn main() {
    let orders = make_orders(1_000_000);
    println!("{} units for {}", total_units(&orders.units), revenue(&orders));

    for step in 0..100 {
        let limit = step * 200;
        let (count, total) = (count_from(&orders.prices, limit), total_from(&orders.prices, limit));
        println!("from {limit}: {count} orders, {total}");
    }
}
