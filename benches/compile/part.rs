use crate::shared::{biggest, total, Priced};
use std::collections::HashMap;

/// What can happen to order NNNN.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateNNNN {
    Open,
    Paid(u64),
    Sent { days: u64, place: String },
    Closed(String),
}

#[derive(Clone, Debug)]
pub struct ItemNNNN {
    name: String,
    count: u64,
    price: u64,
}

#[derive(Clone, Debug)]
pub struct OrderNNNN {
    id: u64,
    items: Vec<ItemNNNN>,
    state: StateNNNN,
}

impl Priced for ItemNNNN {
    fn cost(&self) -> u64 {
        self.count * self.price
    }

    fn label(&self) -> String {
        format!("{}x {}", self.count, self.name)
    }
}

impl Priced for OrderNNNN {
    fn cost(&self) -> u64 {
        total(&self.items)
    }

    fn label(&self) -> String {
        let labels: Vec<String> = self.items.iter().map(|item| item.label()).collect();
        format!("order {}: {}", self.id, labels.join(", "))
    }
}

impl OrderNNNN {
    pub fn new(id: u64) -> Self {
        Self { id, items: Vec::new(), state: StateNNNN::Open }
    }

    pub fn add(&mut self, name: String, count: u64, price: u64) {
        self.items.push(ItemNNNN { name, count, price });
    }

    pub fn is_big(&self) -> bool {
        self.items.len() > 2 || self.cost() > 500
    }

    /// The next state, or why there is none.
    pub fn step(&mut self) -> Result<(), String> {
        let next = match &self.state {
            StateNNNN::Open if self.items.is_empty() => StateNNNN::Closed("empty".into()),
            StateNNNN::Open => StateNNNN::Paid(self.cost()),
            StateNNNN::Paid(amount) if *amount > 1_000 => {
                StateNNNN::Sent { days: 1, place: "NNNN Main Street".into() }
            }
            StateNNNN::Paid(amount) => StateNNNN::Sent { days: 2 + amount % 5, place: "NNNN Side Street".into() },
            StateNNNN::Sent { days: 0, place } => StateNNNN::Closed(format!("arrived at {place}")),
            StateNNNN::Sent { days, place } => StateNNNN::Sent { days: days - 1, place: place.clone() },
            StateNNNN::Closed(reason) => return Err(format!("order {} is closed: {reason}", self.id)),
        };
        self.state = next;
        Ok(())
    }
}

/// The orders that a customer has.
pub struct BookNNNN {
    orders: Vec<OrderNNNN>,
    by_name: HashMap<String, u64>,
}

impl BookNNNN {
    pub fn new() -> Self {
        Self { orders: Vec::new(), by_name: HashMap::new() }
    }

    pub fn put(&mut self, order: OrderNNNN) {
        for item in &order.items {
            *self.by_name.entry(item.name.clone()).or_default() += item.count;
        }
        self.orders.push(order);
    }

    pub fn count(&self, name: &str) -> u64 {
        self.by_name.get(name).copied().unwrap_or(0)
    }

    /// Takes every order as far as it goes, and gives the number of steps.
    pub fn finish(&mut self) -> u64 {
        let mut steps = 0;
        for order in &mut self.orders {
            while order.step().is_ok() {
                steps += 1;
            }
        }
        steps
    }
}

/// Keeps what fits, each changed by `change`.
pub fn pickNNNN<T, U>(items: &[T], fits: impl Fn(&T) -> bool, change: impl Fn(&T) -> U) -> Vec<U> {
    let mut picked = Vec::new();
    for item in items {
        if fits(item) {
            picked.push(change(item));
        }
    }
    picked
}

pub fn fillNNNN(start: u64) -> BookNNNN {
    let names = ["tea", "lamp", "oak", "rope"];
    let mut book = BookNNNN::new();
    for id in 0..4 {
        let mut order = OrderNNNN::new(start + id);
        for (place, name) in names.iter().enumerate() {
            let count = (id + place as u64) % 3;
            if count == 0 {
                continue;
            }
            order.add(name.to_string(), count, start % 7 + EDIT);
        }
        book.put(order);
    }
    book
}

pub fn runNNNN(start: u64) -> u64 {
    let mut book = fillNNNN(start);
    let big = pickNNNN(&book.orders, |order| order.is_big(), |order| order.label());
    let prices = pickNNNN(&book.orders, |order| order.cost() > 3, |order| order.cost() * 2);
    let best = biggest(&book.orders);
    let bonus = if best.len() > 20 { 3 } else { 1 };
    let steps = book.finish();
    let sum = prices.iter().fold(0, |sum, price| (sum + price * bonus) % 1_000_003);
    (sum + steps + book.count("tea") + big.len() as u64) % 1_000_003
}
