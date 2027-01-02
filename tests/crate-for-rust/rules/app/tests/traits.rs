use rules::{Dots, Limit, Once};
use tally_core::{Entry, Ledger, Rule};

fn entry(name: &str, amount: i64) -> Entry {
    Entry { name: name.into(), amount }
}

#[test]
fn a_type_that_shows_its_fields() {
    let mut ledger = Ledger::new();
    ledger.add_rule(Limit::new(5));
    assert_eq!(ledger.add("tea", 3), Ok(()));
    assert_eq!(ledger.add("milk", 4), Err("a rule: milk is 2 over 5".into()));
    assert_eq!(ledger.add("sugar", 2), Ok(()));
}

#[test]
fn one_that_hides_them() {
    let mut ledger = Ledger::new();
    ledger.add_rule(Once::named("twice".into()));
    assert_eq!(ledger.add("tea", 3), Ok(()));
    assert_eq!(ledger.add("milk", 4), Ok(()));
    assert_eq!(ledger.add("tea", 5), Err("twice: tea is there, with 2 in all".into()));
}

#[test]
fn one_with_a_function_in_it() {
    let mut ledger = Ledger::new();
    ledger.add_rule(rules::only_even());
    assert_eq!(ledger.add("tea", 2), Ok(()));
    assert_eq!(ledger.add("milk", 3), Err("a rule: 3 isn't right".into()));
}

#[test]
fn rust_calls_the_methods_itself() {
    let mut once = Once::named("a long name for the rule".into());
    once.added(&entry("tea", 1));
    let (before, label) = (once.refuses(&entry("tea", 1), 0), once.label());
    assert_eq!((before.as_deref(), label), (Some("tea is there, with 1 in all"), "a long name for the rule"));
    assert_eq!(Limit::new(0).label(), "a rule");
}

#[test]
fn another_thread_has_it() {
    let entries = vec![entry("tea", 300), entry("sugar", 20)];
    assert_eq!(tally_core::lines(Dots { width: 8 }, entries), ["tea.....300", "sugar...20"]);
}

#[test]
fn nozomi_gives_it_too() {
    let mut ledger = rules::careful(5);
    assert_eq!(ledger.add("tea", 3), Ok(()));
    assert_eq!(ledger.add("tea", 1), Err("careful: tea is there, with 1 in all".into()));
    assert_eq!(ledger.add("milk", 3), Err("a rule: milk is 1 over 5".into()));
}

#[test]
fn an_error_that_nozomi_gives_to_rust() {
    let limit = |most| -> Result<Limit, Box<dyn std::error::Error>> { Ok(rules::limit_of(most)?) };
    assert_eq!(limit(5).unwrap().most, 5);
    assert_eq!(limit(0).unwrap_err().to_string(), "a limit of 0 lets nothing in");
}
