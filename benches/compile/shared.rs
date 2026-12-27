/// What costs something.
pub trait Priced {
    fn cost(&self) -> u64;
    fn label(&self) -> String;
}

pub fn total<T: Priced>(items: &[T]) -> u64 {
    items.iter().map(|item| item.cost()).sum()
}

/// The label of what costs the most.
pub fn biggest<T: Priced>(items: &[T]) -> String {
    let mut label = String::new();
    let mut most = 0;
    for item in items {
        if item.cost() > most {
            most = item.cost();
            label = item.label();
        }
    }
    label
}
