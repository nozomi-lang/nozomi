//! A type whose mistakes have a type without a public name.

mod inside {
    #[derive(Debug)]
    pub struct NoLevel;
}

#[derive(Debug)]
pub struct Level(pub u8);

impl std::str::FromStr for Level {
    type Err = inside::NoLevel;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse().map(Level).map_err(|_| inside::NoLevel)
    }
}
