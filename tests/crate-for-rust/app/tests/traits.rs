//! `Eq`, `Ord`, `Default` and `Clone` that are written by hand in Nozomi.

use std::collections::BTreeSet;
use traits::{Book, Level, Money, Options, Page, Settings, Shape, Task, Word};

fn word(text: &str) -> Word {
    Word { text: text.into() }
}

#[test]
fn an_order() {
    let task = |name: &str, priority| Task { name: name.into(), priority };
    let mut tasks = [task("rest", 1), task("eat", 5), task("work", 3)];
    tasks.sort();
    assert_eq!(tasks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["eat", "work", "rest"]);
    // `Ord` brings its own `Eq` with it.
    assert_eq!(task("eat", 5), task("drink", 5));

    // 12 and 17 are the same level.
    let levels = BTreeSet::from([12, 25, 17, 3].map(|number| Level { number }));
    assert_eq!(levels.iter().map(|l| l.number / 10).collect::<Vec<_>>(), [0, 1, 2]);
}

#[test]
fn what_is_the_same() {
    assert_eq!(word("Tea"), word("tEA"));
    assert_ne!(word("tea"), word("milk"));
    assert_eq!(Shape::Corners(4), Shape::Named { name: "square".into(), corners: 4 });
    assert_ne!(Shape::Round, Shape::Corners(4));

    let page = |text, corners| Page { word: word(text), shapes: vec![Shape::Corners(corners)] };
    assert_eq!(page("one", 0), Page { word: word("ONE"), shapes: vec![Shape::Round] });
    assert_ne!(page("one", 0), page("one", 1));
}

#[test]
fn a_value_to_start_from() {
    let book = Book::default();
    assert_eq!((book.options.width, book.options.title.as_str(), book.size), (80, "untitled", 0));
    assert_eq!(Options::default().width, 80);
    assert_eq!(traits::most(&Settings::default()), 0);
}

#[test]
fn a_type_that_hides_its_fields() {
    let (one, two) = (traits::money(1), traits::money(2));
    assert!(one < two && two == traits::money(2) && one.max(two) == traits::money(2));
    assert_eq!(traits::cents_of(&Money::default()), 100);

    let money = traits::money(5);
    assert!(!traits::is_rounded(&money) && traits::is_rounded(&money.clone()));
}
