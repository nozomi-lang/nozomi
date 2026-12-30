//! The boxes that built programs fill again, `runtime/boxes.rs`. A wrong one shows in Miri:
//! `cargo +nightly miri test -p nozomi_compiler --test boxes`.

mod boxes {
    include!("../src/runtime/boxes.rs");
}

use boxes::emptied;
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Tells when it is dropped.
struct Loud<'a>(&'static str, &'a RefCell<Vec<&'static str>>);

impl Drop for Loud<'_> {
    fn drop(&mut self) {
        self.1.borrow_mut().push(self.0);
    }
}

struct Two<'a>(Loud<'a>, Loud<'a>);

#[test]
fn a_new_value_gets_the_same_box() {
    let ended = RefCell::new(Vec::new());
    let full = Box::new(Two(Loud("a", &ended), Loud("b", &ended)));
    let at = std::ptr::from_ref(&*full);
    let (Two(a, b), empty) = emptied(full);
    assert!(ended.borrow().is_empty());
    let turned = Box::write(empty, Two(b, a));
    assert_eq!(std::ptr::from_ref(&*turned), at);
    assert_eq!((turned.0 .0, turned.1 .0), ("b", "a"));
    drop(turned);
    assert_eq!(*ended.borrow(), ["b", "a"]);
}

#[test]
fn an_empty_box_ends_without_a_value() {
    let ended = RefCell::new(Vec::new());
    let (value, empty) = emptied(Box::new(Loud("a", &ended)));
    drop(empty);
    assert!(ended.borrow().is_empty());
    drop(value);
    assert_eq!(*ended.borrow(), ["a"]);
}

/// Each value is dropped once, and the box is freed.
#[test]
fn a_panic_before_it_is_full() {
    for is_early in [true, false] {
        let ended = RefCell::new(Vec::new());
        let stop = |of: Loud| -> Loud { panic!("while it had {}", of.0) };
        let result = catch_unwind(AssertUnwindSafe(|| {
            let (Two(a, b), empty) = emptied(Box::new(Two(Loud("a", &ended), Loud("b", &ended))));
            // The box is already on its way to `write`, or still a variable.
            let a = if is_early { stop(a) } else { a };
            Box::write(empty, Two(a, stop(b)))
        }));
        assert!(result.is_err());
        ended.borrow_mut().sort_unstable();
        assert_eq!(*ended.borrow(), ["a", "b"]);
    }
}

#[test]
fn sizes_and_alignments() {
    #[repr(align(128))]
    struct Wide(u8);

    let ((), empty) = emptied(Box::new(()));
    Box::write(empty, ());
    let (Wide(n), empty) = emptied(Box::new(Wide(1)));
    assert_eq!(Box::write(empty, Wide(n + 1)).0, 2);
    let (all, empty) = emptied(Box::new([7_u8; 1000]));
    assert_eq!(*Box::write(empty, all), all);
}
