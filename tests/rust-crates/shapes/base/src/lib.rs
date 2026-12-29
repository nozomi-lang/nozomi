//! What `shapes` shows as its own, with `pub use shapes_base::*`.

#[derive(Debug, Clone)]
pub struct Depth {
    pub meters: f64,
}

pub trait Deepen {
    fn deepen(&self, by: f64) -> Depth;
}
impl Deepen for f64 {
    fn deepen(&self, by: f64) -> Depth {
        Depth { meters: self + by }
    }
}

pub fn deepest(all: Vec<Depth>) -> Option<Depth> {
    all.into_iter().max_by(|a, b| a.meters.total_cmp(&b.meters))
}

pub mod units {
    pub const FATHOM: f64 = 1.8288;
}

pub fn old_pack(label: &str) -> shapes_packs::Pack {
    shapes_packs::Pack::named(label)
}
