//! What `shapes` shows one by one, and what it doesn't show.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Month(pub u8);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moon;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Day {
    pub month: Month,
    pub number: u8,
    pub moon: Option<Moon>,
}
