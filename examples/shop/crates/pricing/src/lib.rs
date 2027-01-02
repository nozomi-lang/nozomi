// Made by `nozomi build --crate ../../pricing/pricing.nz`. Changes here are lost.
// What Nozomi adds here may be used, changed and passed on under any terms.
//! What the customers of the shop pay. It is written in Nozomi, in the folder `pricing`.

#![cfg_attr(rustfmt, rustfmt::skip)]
#![allow(warnings, clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction, clippy::cargo)]
#![allow(rustdoc::all)]

mod nozomi;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shipping {
    /// From 50 euros on.
    Free,
    Paid {
        cents: u64,
    },
}

/// All that a customer has ordered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bill {
    pub customer: String,
    /// The orders and the shipping, in cents.
    pub cents: u64,
    pub shipping: Shipping,
}

/// A bill for each customer who still has to pay, the highest first.
pub fn bills(orders: &[orders::Order]) -> Vec<Bill> {
    nozomi::from_rust::bills(orders)
}

/// Cents as people read them: `€12.50`.
pub fn euros(cents: u64) -> String {
    nozomi::from_rust::euros(cents)
}
