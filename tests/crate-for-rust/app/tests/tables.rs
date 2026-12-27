//! Maps and sets, which are Rust's own `HashMap` and `HashSet`.

use std::collections::{HashMap, HashSet};
use tables::{Folder, Kind, Shelf};

fn prices() -> HashMap<String, u64> {
    [("tea", 2), ("jam", 40)].map(|(name, price)| (name.to_string(), price)).into()
}

fn set(names: &[&str]) -> HashSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn tables_go_in_and_out() {
    let words = tables::count("to be or not to be");
    assert_eq!((words.len(), words["be"], words.get("tea")), (4, 2, None));
    assert_eq!(tables::total(&prices()), 42);
    assert_eq!(tables::total(&HashMap::new()), 0);

    let more = HashMap::from([("tea".to_string(), 3), ("oak".to_string(), 1)]);
    let all = tables::merge(prices(), more);
    assert_eq!(all, HashMap::from([("tea".to_string(), 3), ("jam".to_string(), 40), ("oak".to_string(), 1)]));
}

#[test]
fn what_nozomi_changes_is_changed_in_rust() {
    let mut all = prices();
    tables::raise(&mut all, 10);
    assert_eq!((all["tea"], all["jam"]), (12, 50));

    let mut names = set(&["tea"]);
    assert!(tables::add(&mut names, "jam") && !tables::add(&mut names, "tea"));
    assert_eq!(names, set(&["tea", "jam"]));

    let mut shelf = Shelf { prices: prices(), tags: HashSet::new() };
    tables::restock(&mut shelf, "tea");
    assert_eq!((shelf.prices["tea"], shelf.tags), (3, set(&["new"])));
}

#[test]
fn keys_and_values_of_all_kinds() {
    let items = [(Kind::Fruit, "fig".to_string()), (Kind::Other(1), "tea".into()), (Kind::Fruit, "date".into())];
    let kinds = tables::by_kind(&items);
    assert_eq!(kinds[&Kind::Fruit], ["fig", "date"]);
    assert_eq!(kinds[&Kind::Other(1)], ["tea"]);

    let letters = tables::by_letter(&["tea".into(), "toast".into(), "jam".into()]);
    assert_eq!((&letters[&'t'][..], &letters[&'j'][..]), (&["tea".into(), "toast".into()][..], &["jam".into()][..]));

    let shelves = tables::shelves(&[prices(), HashMap::new()]);
    assert_eq!((&shelves[0].prices, shelves[1].prices.len()), (&prices(), 0));
}

#[test]
fn sets_go_in_and_out() {
    assert_eq!(tables::unique(vec![3, 1, 3]), HashSet::from([1, 3]));
    assert!(tables::has(&set(&["tea"]), "tea") && !tables::has(&HashSet::new(), "tea"));
    let these = HashSet::from([(1, "a".to_string()), (2, "b".to_string())]);
    assert_eq!(tables::shared(&these, &HashSet::from([(2, "b".to_string())])).len(), 1);
}

#[test]
fn a_function_in_rust_gets_them() {
    assert_eq!(tables::cheap(&prices(), |_, price| price < 10), set(&["tea"]));
    assert_eq!(tables::answer(|prices, small| prices["jam"] + u64::from(small.contains(&2))), 41);
}

#[test]
fn a_map_in_its_own_enum_is_a_plain_one() {
    let files = HashMap::from([("a".to_string(), Folder::File(3)), ("b".to_string(), Folder::File(4))]);
    let folder = tables::inside(Folder::Folder(files), "home".into());
    assert_eq!(tables::size(&folder), 7);
    let Folder::Folder(outer) = folder else { panic!() };
    assert!(matches!(&outer["home"], Folder::Folder(files) if files.len() == 2));
}
