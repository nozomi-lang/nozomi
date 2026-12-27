//! Types from Nozomi whose fields Rust doesn't see: a name for a value, and functions
//! that work with it.

use std::collections::HashSet;

fn counter(names: &[&str]) -> hidden::Counter {
    let mut counter = hidden::new_counter();
    names.iter().for_each(|name| hidden::add(&mut counter, name, 1));
    counter
}

#[test]
fn a_value_stays_where_it_is() {
    let mut counter = counter(&["tea", "milk", "tea"]);
    hidden::add(&mut counter, "milk", 10);
    assert_eq!((hidden::count(&counter, "tea"), hidden::count(&counter, "milk")), (2, 11));
    assert_eq!((hidden::count(&counter, "salt"), hidden::steps(&counter)), (0, 4));
}

#[test]
fn it_has_the_traits_that_it_has_in_nozomi() {
    let mut one = counter(&["tea"]);
    let copy = one.clone();
    hidden::add(&mut one, "tea", 1);
    assert_eq!((hidden::count(&one, "tea"), hidden::count(&copy, "tea")), (2, 1));
    assert_eq!(format!("{one:?}"), "Counter { .. }");

    let (first, second) = (hidden::first(), hidden::next(hidden::first()));
    assert!(first < second);
    assert_eq!(format!("{second}"), "v2");
    assert_eq!(hidden::newest(&HashSet::from([first, second])), Some(second));
    assert_eq!(hidden::newest(&HashSet::new()), None);
}

#[test]
fn lists_and_other_types_have_it_too() {
    let counters = vec![counter(&["tea", "tea"]), counter(&["milk"])];
    assert_eq!(hidden::largest(&counters), Some(2));
    let all = hidden::together(counters);
    assert_eq!(hidden::steps(&all), 2);

    let shelf = hidden::shelf("tea".into(), all.clone());
    let hidden::Shelf { counter, versions, .. } = shelf.clone();
    assert_eq!((hidden::steps(&counter), versions), (hidden::steps(&all), vec![hidden::first()]));
    assert_eq!(format!("{:?}", shelf), "Shelf { label: \"tea\", counter: Counter { .. }, versions: [Version { .. }] }");
}

#[test]
fn a_function_of_rust_gets_one() {
    let counters = [counter(&["tea"]), counter(&["tea", "tea"])];
    assert!(hidden::is_any(&counters, |counter| hidden::count(counter, "tea") == 2));
    assert!(!hidden::is_any(&counters, |counter| hidden::steps(counter) > 2));
}

#[test]
fn it_can_have_what_rust_could_not_copy() {
    let rules = hidden::with_length(hidden::with_length(hidden::new_rules(), 5), 3);
    assert!(hidden::allows(&rules, "tea") && !hidden::allows(&rules, "milk"));

    assert!(hidden::chosen(|n| hidden::with_length(hidden::new_rules(), n as usize), "milk"));

    let many = hidden::many_rules(3);
    assert_eq!((many.len(), many[2].0.as_str(), hidden::allows(&many[2].1, "tea")), (3, "rules 2", true));

    let ticket = hidden::ticket("Ada".into());
    assert_eq!(hidden::name_of(&ticket), "Ada");
    drop(ticket);
}
