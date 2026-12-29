//! A `Duration` of Nozomi is the one of Rust's library here.

use std::collections::{HashMap, HashSet};
use std::time::Duration;
use waits::{Limit, Wait};

const SECOND: Duration = Duration::from_secs(1);

fn millis(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn they_go_in_and_come_out() {
    assert_eq!(waits::total(&[SECOND, millis(500), Duration::from_nanos(1)]), Duration::new(1, 500_000_001));
    assert_eq!((waits::longest(&[millis(3), SECOND]), waits::longest(&[])), (Some(SECOND), None));

    let mut time = millis(7);
    waits::double(&mut time);
    let mut times = vec![time, SECOND];
    waits::add_to_all(&mut times, millis(1));
    assert_eq!(times, [millis(15), millis(1001)]);

    let names = HashMap::from([("tea".to_string(), SECOND), ("bread".to_string(), millis(2))]);
    assert_eq!(waits::by_name(&names), [("bread".to_string(), millis(2)), ("tea".to_string(), SECOND)]);
}

#[test]
fn they_are_in_other_types() {
    let limit = Limit { each: millis(400), tries: 2 };
    assert_eq!(limit.whole(), millis(800));
    assert_eq!(waits::left_after(limit, |i| millis(100 * u64::from(i))), Ok(millis(700)));
    assert_eq!(waits::left_after(limit, |_| SECOND), Err("1s is longer than 800ms".into()));

    let limits = HashMap::from([(SECOND, limit), (millis(3), Limit::default())]);
    assert!(waits::limit_of(&limits, SECOND) == Some(limit) && waits::limit_of(&limits, millis(4)).is_none());
    assert!(waits::limit_of(&limits, millis(3)) == Some(Limit { each: Duration::ZERO, tries: 0 }));
    assert!(HashSet::from([limit]).contains(&limit));

    let growing = Wait::Growing { from: millis(10), most: Some(millis(50)) };
    assert_eq!((waits::next(growing.clone(), 2), waits::next(growing, 3)), (millis(40), millis(50)));
    assert_eq!((waits::next(Wait::Fixed(SECOND), 9), waits::next(Wait::No, 1)), (SECOND, Duration::ZERO));
    assert_eq!(waits::shown(millis(1500)), "1.50s 1.50s Some 1.50s");
}

/// Rust's own can be 584 billion years long.
#[test]
fn one_that_is_too_long_is_a_panic() {
    let longest = Duration::from_nanos(u64::MAX);
    assert_eq!(waits::total(&[longest]), longest);

    let panic = std::panic::catch_unwind(|| waits::total(&[longest + Duration::from_nanos(1)])).unwrap_err();
    let said = panic.downcast_ref::<String>().unwrap();
    assert!(said.contains("are too long: a Duration can't be longer than 584 years"), "{said}");
}
