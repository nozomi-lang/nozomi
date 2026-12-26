//! Uses the crates `pricing` and `greeting`, which are written in Nozomi.

use pricing::{Item, Problem};
use std::error::Error;

pub fn tea(count: u32) -> Item {
    Item { name: "tea".into(), cents: 250, count }
}

/// What `?` needs of an error.
pub fn price(items: &[Item]) -> Result<u64, Box<dyn Error>> {
    for item in items {
        pricing::check(item).map_err(explain)?;
    }

    Ok(pricing::total(items))
}

fn explain(problem: Problem) -> String {
    match problem {
        Problem::Empty => "a name is missing".into(),
        Problem::Unknown(name) => format!("nobody knows `{name}`"),
        Problem::TooMany { name, count } => format!("{count} x {name} is too many"),
    }
}
