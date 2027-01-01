//! A type that is made from a few others, of which one has numbers in it, as the `Position` of
//! `ratatui`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub corner: Spot,
    pub size: u16,
}

impl From<(u16, u16)> for Spot {
    fn from((x, y): (u16, u16)) -> Self {
        Spot { x, y }
    }
}

impl From<Field> for Spot {
    fn from(field: Field) -> Self {
        field.corner
    }
}

impl From<(Spot, u16)> for Field {
    fn from((corner, size): (Spot, u16)) -> Self {
        Field { corner, size }
    }
}
