//! Shows what each customer has to pay: `cargo run -p checkout orders.txt`. The crate
//! `pricing` is written in Nozomi.

use pricing::Shipping;
use std::error::Error;
use std::{env, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let path = env::args().nth(1).ok_or("which file has the orders?")?;
    let orders = orders::read_orders(&fs::read_to_string(path)?)?;

    for bill in pricing::bills(&orders) {
        let shipping = match bill.shipping {
            Shipping::Free => "with free shipping".to_string(),
            Shipping::Paid { cents } => format!("with {} for shipping", pricing::euros(cents)),
        };
        println!("{:<4} {:>9}  {shipping}", bill.customer, pricing::euros(bill.cents));
    }

    Ok(())
}
