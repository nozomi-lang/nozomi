//! Results that lend the items of a list.

pub fn those<T>(all: &[T], from: usize) -> Vec<&T> {
    all.iter().skip(from).collect()
}
pub fn ends<T>(all: &[T]) -> (&T, &T) {
    (&all[0], &all[all.len() - 1])
}
pub fn numbered<T>(all: &[T]) -> Vec<(usize, &T)> {
    all.iter().enumerate().collect()
}
pub fn if_any<T>(all: &[T]) -> Option<Vec<&T>> {
    (!all.is_empty()).then(|| all.iter().collect())
}
