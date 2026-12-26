//! The orders of a shop, for all of its programs.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    Open,
    Paid,
    Sent { days: u32 },
}

#[derive(Debug, Clone)]
pub struct Order {
    pub customer: String,
    pub cents: u64,
    pub status: Status,
}

impl Order {
    /// Has it been on its way for more than a week?
    pub fn is_late(&self) -> bool {
        matches!(self.status, Status::Sent { days } if days > 7)
    }
}

/// A line that isn't an order.
#[derive(Debug)]
pub struct Unreadable(pub String);

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "`{}` isn't an order", self.0)
    }
}

impl std::error::Error for Unreadable {}

/// Reads one order from each line, such as `ada 1250 sent 3`.
pub fn read_orders(text: &str) -> Result<Vec<Order>, Unreadable> {
    text.lines().map(|line| read_order(line).ok_or_else(|| Unreadable(line.into()))).collect()
}

fn read_order(line: &str) -> Option<Order> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let (customer, cents, status) = match words[..] {
        [customer, cents, "open"] => (customer, cents, Status::Open),
        [customer, cents, "paid"] => (customer, cents, Status::Paid),
        [customer, cents, "sent", days] => (customer, cents, Status::Sent { days: days.parse().ok()? }),
        _ => return None,
    };
    Some(Order { customer: customer.into(), cents: cents.parse().ok()?, status })
}
