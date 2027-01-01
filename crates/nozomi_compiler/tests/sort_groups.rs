//! How built programs sort many items, `runtime/sort_groups.rs`.

use nozomi_compiler::sort_groups;
use std::cmp::Ordering;

const MANY: usize = 400_000;

/// Numbers that look random, but are the same each time.
fn numbers() -> impl Iterator<Item = u64> {
    std::iter::successors(Some(88_172_645_463_325_252_u64), |x| {
        let x = x ^ (x << 13);
        let x = x ^ (x >> 7);
        Some(x ^ (x << 17))
    })
}

/// With Rust's own sort for each group.
fn sort_in_groups<T>(items: &mut [T], mut order: impl FnMut(&T, &T) -> Ordering, has_borrows: bool) -> bool {
    sort_groups::sort_in_groups(items, &mut order, |group, order| group.sort_by(order), has_borrows)
}

/// Each text comes with its place, which the order doesn't look at. So this also
/// shows if equal texts change places.
fn is_sorted_like_rust(texts: impl Iterator<Item = String>, in_groups: bool) {
    let mut items: Vec<(String, usize)> = texts.zip(0..).collect();
    let mut expected = items.clone();
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    let before = items.clone();

    assert_eq!(sort_in_groups(&mut items, |a, b| a.0.cmp(&b.0), false), in_groups);
    assert!(items == if in_groups { expected } else { before });
}

#[test]
fn many_texts_are_sorted_in_groups() {
    is_sorted_like_rust(numbers().map(|n| n.to_string()).take(MANY), true);
    is_sorted_like_rust(numbers().map(|n| (n % 100_000).to_string()).take(1_000_000), true);
}

#[test]
fn equal_texts_keep_their_order() {
    is_sorted_like_rust(numbers().map(|n| (n % 5).to_string()).take(MANY), true);
    is_sorted_like_rust(numbers().map(|n| (n % 1000).min(400).to_string()).take(MANY), true);
}

#[test]
fn all_in_the_upper_half() {
    let low = numbers().map(|n| if n % 50 == 0 { "0".into() } else { format!("1{}", n % 7) });
    is_sorted_like_rust(low.take(MANY), true);
}

#[test]
fn rust_sorts_the_rest() {
    let in_order = |i: usize| format!("{i:09}");
    is_sorted_like_rust((0..MANY).map(in_order), false);
    is_sorted_like_rust((0..MANY).rev().map(in_order), false);
    is_sorted_like_rust((0..MANY).map(|_| "same".into()), false);
    is_sorted_like_rust(numbers().map(|n| n.to_string()).take(1000), false);
    is_sorted_like_rust(std::iter::empty(), false);

    let mut plain: Vec<u64> = numbers().take(MANY).collect();
    assert!(!sort_in_groups(&mut plain, u64::cmp, false));
}

#[test]
fn borrowed_texts_are_sorted_in_groups_too() {
    let texts: Vec<String> = numbers().map(|n| (n % 100_000).to_string()).take(MANY).collect();
    let mut items: Vec<(&str, usize)> = texts.iter().map(|t| &**t).zip(0..).collect();
    let mut expected = items.clone();
    expected.sort_by_key(|item| item.0);

    assert!(!sort_in_groups(&mut items, |a, b| a.0.cmp(b.0), false));
    assert!(sort_in_groups(&mut items, |a, b| a.0.cmp(b.0), true));
    assert!(items == expected);
}

/// Rust may refuse an order that contradicts itself, but no item gets lost.
#[test]
fn a_wrong_order_loses_nothing() {
    let mut random = numbers();
    let mut items: Vec<String> = numbers().map(|n| n.to_string()).take(MANY).collect();
    let mut before = items.clone();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        sort_in_groups(&mut items, |_, _| random.next().cmp(&Some(1 << 63)), false)
    }));
    items.sort();
    before.sort();
    assert!(items == before);
}
