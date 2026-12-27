//! Generic functions from Nozomi, with Rust's own types and those of the `.nzi`.

use generic::{Field, Square};

fn field(name: &str, width: u32) -> Field {
    Field { width, height: 2, name: name.into() }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| word.to_string()).collect()
}

#[test]
fn numbers_and_text() {
    assert_eq!(generic::largest(&[3_u8, 9, 4]), Some(9));
    assert_eq!(generic::largest(&[-3_i128, -9]), Some(-3));
    assert_eq!(generic::largest::<char>(&[]), None);
    assert_eq!(generic::largest(&words(&["tea", "water", "milk"])), Some("water".into()));
    assert_eq!((generic::smaller('a', 'b'), generic::smaller("b".to_string(), "a".to_string())), ('a', "a".into()));
    assert_eq!(generic::line(&[0.5, 2.0]), "0.5, 2.0");
}

#[test]
fn types_of_the_interface() {
    let fields = [field("north", 3), field("south", 5)];
    assert_eq!(generic::largest(&fields).unwrap().name, "south");
    assert!(generic::has(&fields, &field("north", 3)) && !generic::has(&fields, &field("north", 4)));
    assert_eq!((generic::total_area(&fields), generic::total_area(&[Square { side: 3 }])), (16, 9));

    let tickets = [generic::ticket(7), generic::ticket(3)];
    assert_eq!(generic::number_of(&generic::largest(&tickets).unwrap()), 7);
}

#[test]
fn a_borrow_and_a_function() {
    assert!(generic::has(&[1_u32, 2], &2) && !generic::has(&words(&["tea"]), &"milk".to_string()));
    assert_eq!(generic::keep(&[1_u64, 2, 3], |n| *n > 1), [2, 3]);
    assert_eq!(generic::keep(&words(&["tea", "milk"]), |word| word.len() > 3), ["milk"]);
    assert_eq!(generic::keep(&[field("north", 3), field("south", 5)], |f| f.width > 3).len(), 1);

    let mut sum = 0;
    generic::each(&[1_u8, 2, 3], |n| sum += n);
    let mut all = String::new();
    generic::each(&words(&["tea", "milk"]), |word| all += word);
    assert_eq!((sum, all.as_str()), (6, "teamilk"));

    let doubled = generic::try_all(vec![1_u8, 100], |n| n.checked_mul(2).ok_or(format!("{n} is too much")));
    assert_eq!(doubled, Ok(vec![2, 200]));
    let doubled = generic::try_all(vec![1_u8, 200], |n| n.checked_mul(2).ok_or(format!("{n} is too much")));
    assert_eq!(doubled, Err("200 is too much".into()));
}

#[test]
fn lists_and_maps() {
    let counts = generic::counts(words(&["tea", "milk", "tea"]));
    assert_eq!((counts.len(), counts["tea"]), (2, 2));

    let mut squares = vec![Square { side: 1 }, Square { side: 2 }];
    generic::turn(&mut squares);
    assert_eq!(squares, [Square { side: 2 }, Square { side: 1 }]);
}

/// A function of Rust that works with the same types.
fn both_ends<T: generic::Largest + Clone>(all: &[T]) -> Option<(T, T)> {
    Some((all.first()?.clone(), generic::largest(all)?))
}

#[test]
fn rust_can_name_the_bound() {
    assert_eq!(both_ends(&[2, 8, 5]), Some((2, 8)));
}
