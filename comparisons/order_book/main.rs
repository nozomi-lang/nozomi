//! The order book of `src`, with the same structure, in Rust.

use std::num::NonZeroU32;
use std::time::Instant;

const PRICES: usize = 262_144;
const MESSAGE: usize = 16;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Buy,
    Sell,
}

impl Side {
    fn other(self) -> Side {
        match self {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        }
    }
}

#[derive(Clone, Copy)]
enum Message {
    Limit { number: u32, side: Side, price: u32, quantity: u32 },
    Market { number: u32, side: Side, quantity: u32 },
    Cancel(u32),
    Change { number: u32, price: u32, quantity: u32 },
}

impl Message {
    fn from_bytes(bytes: &[u8]) -> Option<Message> {
        let part = |i: usize| Some(u32::from_le_bytes(bytes.get(4 * i..4 * i + 4)?.try_into().ok()?));
        let (kind, number, price, quantity) = (part(0)?, part(1)?, part(2)?, part(3)?);

        if price as usize >= PRICES {
            return None;
        }

        Some(match kind {
            0 => Message::Limit { number, side: Side::Buy, price, quantity },
            1 => Message::Limit { number, side: Side::Sell, price, quantity },
            2 => Message::Market { number, side: Side::Buy, quantity },
            3 => Message::Market { number, side: Side::Sell, quantity },
            4 => Message::Cancel(number),
            5 => Message::Change { number, price, quantity },
            _ => return None,
        })
    }

    fn read(path: &str) -> Vec<Message> {
        let bytes = std::fs::read(path).expect("the file can be read");
        let messages = bytes.chunks(MESSAGE).map(Message::from_bytes);
        messages.collect::<Option<_>>().expect("every message is right")
    }
}

/// A set of prices with three layers of bits.
struct Prices {
    layers: [Vec<u64>; 3],
}

impl Prices {
    fn new() -> Prices {
        Prices { layers: [vec![0; 1], vec![0; 64], vec![0; 4096]] }
    }

    fn insert(&mut self, price: u32) {
        let mut at = price;

        for layer in self.layers.iter_mut().rev() {
            layer[at as usize / 64] |= 1 << (at % 64);
            at /= 64;
        }
    }

    fn remove(&mut self, price: u32) {
        let mut at = price;

        for layer in self.layers.iter_mut().rev() {
            let bits = &mut layer[at as usize / 64];
            *bits &= !(1 << (at % 64));

            if *bits != 0 {
                return;
            }

            at /= 64;
        }
    }

    fn lowest(&self) -> Option<u32> {
        let mut at = 0;

        for layer in &self.layers {
            let bits = layer[at as usize];

            if bits == 0 {
                return None;
            }

            at = at * 64 + bits.trailing_zeros();
        }

        Some(at)
    }

    fn highest(&self) -> Option<u32> {
        let mut at = 0;

        for layer in &self.layers {
            let bits = layer[at as usize];

            if bits == 0 {
                return None;
            }

            at = at * 64 + 63 - bits.leading_zeros();
        }

        Some(at)
    }
}

struct Trade {
    maker: u32,
    taker: u32,
    price: u32,
    quantity: u32,
}

/// The place of an order in `Orders`, plus one.
#[derive(Clone, Copy)]
struct Id(NonZeroU32);

struct Order {
    number: u32,
    side: Side,
    price: u32,
    quantity: u32,
    before: Option<Id>,
    after: Option<Id>,
}

/// All orders that wait, and those that are gone, linked by `after`.
struct Orders {
    all: Vec<Order>,
    free: Option<Id>,
}

impl Orders {
    fn get(&mut self, id: Id) -> &mut Order {
        &mut self.all[id.0.get() as usize - 1]
    }

    fn keep(&mut self, order: Order) -> Id {
        if let Some(id) = self.free {
            self.free = self.get(id).after;
            *self.get(id) = order;
            return id;
        }

        self.all.push(order);
        Id(NonZeroU32::new(self.all.len() as u32).expect("it isn't empty"))
    }
}

#[derive(Clone, Copy)]
struct Queue {
    first: Option<Id>,
    last: Option<Id>,
}

struct Half {
    queues: Vec<Queue>,
    prices: Prices,
}

impl Half {
    fn new() -> Half {
        Half { queues: vec![Queue { first: None, last: None }; PRICES], prices: Prices::new() }
    }
}

struct Book {
    buys: Half,
    sells: Half,
    orders: Orders,
    /// Where an order is, by its number.
    places: Vec<Option<Id>>,
}

impl Book {
    fn new(numbers: usize) -> Book {
        let orders = Orders { all: vec![], free: None };
        Book { buys: Half::new(), sells: Half::new(), orders, places: vec![None; numbers] }
    }

    fn handle(&mut self, message: Message, mut on_trade: impl FnMut(Trade)) {
        match message {
            Message::Limit { number, side, price, quantity } => self.limit(number, side, price, quantity, on_trade),
            Message::Market { number, side, quantity } => {
                let worst = if side == Side::Buy { u32::MAX } else { 0 };
                self.trade(number, side, worst, quantity, &mut on_trade);
            }
            Message::Cancel(number) => {
                if let Some(id) = self.places[number as usize] {
                    self.remove(id);
                }
            }
            Message::Change { number, price, quantity } => self.change(number, price, quantity, on_trade),
        }
    }

    fn limit(&mut self, number: u32, side: Side, price: u32, quantity: u32, mut on_trade: impl FnMut(Trade)) {
        if self.places[number as usize].is_some() {
            return;
        }

        let left = self.trade(number, side, price, quantity, &mut on_trade);

        if left > 0 {
            self.add(number, side, price, left);
        }
    }

    fn change(&mut self, number: u32, price: u32, quantity: u32, on_trade: impl FnMut(Trade)) {
        let Some(id) = self.places[number as usize] else { return };
        let order = self.orders.get(id);
        let side = order.side;

        if price == order.price && quantity <= order.quantity && quantity > 0 {
            order.quantity = quantity;
        } else {
            self.remove(id);
            self.limit(number, side, price, quantity, on_trade);
        }
    }

    fn clear(&mut self) {
        for number in 0..self.places.len() {
            if let Some(id) = self.places[number] {
                self.remove(id);
            }
        }
    }

    /// Trades with the best orders of the other side, up to `limit`, and gives what is left.
    fn trade(&mut self, number: u32, side: Side, limit: u32, quantity: u32, on_trade: &mut impl FnMut(Trade)) -> u32 {
        let mut left = quantity;

        while left > 0 {
            let Some(price) = self.best(side.other()) else { break };

            if if side == Side::Buy { price > limit } else { price < limit } {
                break;
            }

            let id = self.half(side.other()).queues[price as usize].first.expect("the price has an order");
            let order = self.orders.get(id);
            let traded = left.min(order.quantity);
            left -= traded;
            order.quantity -= traded;
            on_trade(Trade { maker: order.number, taker: number, price, quantity: traded });

            if order.quantity == 0 {
                self.remove(id);
            }
        }

        left
    }

    fn best(&self, side: Side) -> Option<u32> {
        match side {
            Side::Buy => self.buys.prices.highest(),
            Side::Sell => self.sells.prices.lowest(),
        }
    }

    fn half(&mut self, side: Side) -> &mut Half {
        match side {
            Side::Buy => &mut self.buys,
            Side::Sell => &mut self.sells,
        }
    }

    fn add(&mut self, number: u32, side: Side, price: u32, quantity: u32) {
        let last = self.half(side).queues[price as usize].last;
        let id = self.orders.keep(Order { number, side, price, quantity, before: last, after: None });
        self.places[number as usize] = Some(id);

        if let Some(last) = last {
            self.orders.get(last).after = Some(id);
        }

        let half = self.half(side);
        let queue = &mut half.queues[price as usize];
        queue.last = Some(id);

        if last.is_none() {
            queue.first = Some(id);
            half.prices.insert(price);
        }
    }

    fn remove(&mut self, id: Id) {
        let free = self.orders.free.replace(id);
        let order = self.orders.get(id);
        let Order { number, side, price, before, after, .. } = *order;
        order.after = free;
        self.places[number as usize] = None;

        if let Some(before) = before {
            self.orders.get(before).after = after;
        }

        if let Some(after) = after {
            self.orders.get(after).before = before;
        }

        let half = self.half(side);
        let queue = &mut half.queues[price as usize];

        if before.is_none() {
            queue.first = after;
        }

        if after.is_none() {
            queue.last = before;
        }

        if queue.first.is_none() {
            half.prices.remove(price);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Checksum {
    count: u64,
    value: u64,
}

impl Checksum {
    fn new() -> Checksum {
        Checksum { count: 0, value: 0xcbf29ce484222325 }
    }

    fn add(&mut self, trade: Trade) {
        self.count += 1;

        for part in [trade.maker, trade.taker, trade.price, trade.quantity] {
            self.value = (self.value ^ part as u64).wrapping_mul(0x100000001b3);
        }
    }
}

/// How many times were how long.
struct Times {
    counts: Vec<u32>,
    total: u64,
    slowest: u64,
}

impl Times {
    fn new() -> Times {
        Times { counts: vec![0; 65536], total: 0, slowest: 0 }
    }

    fn add(&mut self, nanos: u64) {
        let last = self.counts.len() - 1;
        self.counts[(nanos as usize).min(last)] += 1;
        self.total += nanos;
        self.slowest = self.slowest.max(nanos);
    }

    fn len(&self) -> u64 {
        self.counts.iter().map(|&count| count as u64).sum()
    }

    fn quantile(&self, part: f64) -> u64 {
        let mut left = (self.len() as f64 * part).ceil() as u64;

        for (nanos, &count) in self.counts.iter().enumerate() {
            if count as u64 >= left {
                return nanos as u64;
            }

            left -= count as u64;
        }

        self.slowest
    }
}

impl std::fmt::Display for Times {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:.1}", self.total as f64 / self.len() as f64)?;

        for part in [0.5, 0.99, 0.999, 0.9999] {
            write!(f, " {}", self.quantile(part))?;
        }

        write!(f, " {}", self.slowest)
    }
}

struct Clock {
    start: Instant,
    last: u64,
}

impl Clock {
    fn new() -> Clock {
        Clock { start: Instant::now(), last: 0 }
    }

    fn lap(&mut self) -> u64 {
        let now = self.start.elapsed().as_nanos() as u64;
        let nanos = now - self.last;
        self.last = now;
        nanos
    }
}

/// The times of the same things on many days.
struct Days {
    totals: Vec<u64>,
    slowest: Vec<u64>,
    count: u64,
    clock: Clock,
}

impl Days {
    fn new(things: usize) -> Days {
        Days { totals: vec![0; things], slowest: vec![0; things], count: 0, clock: Clock::new() }
    }

    fn start(&mut self) {
        self.count += 1;
        self.clock = Clock::new();
    }

    fn add(&mut self, i: usize) {
        let nanos = self.clock.lap();
        self.totals[i] += nanos;
        self.slowest[i] = self.slowest[i].max(nanos);
    }

    fn averages(&self) -> Times {
        let mut times = Times::new();

        for (total, slowest) in self.totals.iter().zip(&self.slowest) {
            times.add((total - slowest) / (self.count - 1));
        }

        times
    }
}

fn day(book: &mut Book, messages: &[Message]) -> Checksum {
    book.clear();
    let mut sum = Checksum::new();

    for &message in messages {
        book.handle(message, |trade| sum.add(trade));
    }

    sum
}

fn measured(book: &mut Book, messages: &[Message], batch: usize, expected: Checksum) -> Times {
    book.clear();
    let mut sum = Checksum::new();
    let mut times = Times::new();
    let mut clock = Clock::new();

    for part in messages.chunks(batch) {
        for &message in part {
            book.handle(message, |trade| sum.add(trade));
        }

        times.add(clock.lap());
    }

    assert_eq!(sum, expected);
    times
}

fn averages(book: &mut Book, messages: &[Message], count: usize) -> Times {
    let expected = day(book, messages);
    let mut days = Days::new(messages.len());

    for _ in 0..count {
        book.clear();
        let mut sum = Checksum::new();
        days.start();

        for (i, &message) in messages.iter().enumerate() {
            book.handle(message, |trade| sum.add(trade));
            days.add(i);
        }

        assert_eq!(sum, expected);
    }

    days.averages()
}

fn clock(messages: usize, count: usize) -> Times {
    let mut days = Days::new(messages);

    for _ in 0..count {
        days.start();

        for i in 0..messages {
            days.add(i);
        }
    }

    days.averages()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str, default: usize| {
        let at = args.iter().position(|arg| arg == name);
        at.map_or(default, |at| args[at + 1].parse().expect("a number"))
    };
    let messages = Message::read(&args[0]);
    let mut book = Book::new(messages.len());

    if args.iter().any(|arg| arg == "--trades") {
        for &message in &messages {
            book.handle(message, |t| println!("{} {} {} {}", t.maker, t.taker, t.price, t.quantity));
        }

        return;
    }

    let expected = day(&mut book, &messages);
    let start = Instant::now();
    let sum = day(&mut book, &messages);
    let all = start.elapsed().as_nanos();
    assert_eq!(sum, expected);
    println!("trades: {} {:016x}", sum.count, sum.value);
    println!("all: {all}");
    println!("single: {}", measured(&mut book, &messages, 1, expected));
    println!("batch: {}", measured(&mut book, &messages, option("--batch", 64), expected));
    let (first, days) = (&messages[..messages.len().min(1_000_000)], option("--days", 50));
    println!("average: {}", averages(&mut book, first, days));
    println!("clock: {}", clock(first.len(), days));
}
