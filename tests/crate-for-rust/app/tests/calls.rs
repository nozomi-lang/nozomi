//! Each kind of function that a crate from Nozomi can have.

use app::{price, tea};
use pricing::{Code, Item, Parcel, Problem, Size};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};

fn cake() -> Item {
    Item { name: String::from("cake"), cents: 199, count: 1 }
}

#[test]
fn borrowed_lists_and_text() {
    let items = [tea(2), cake()];
    assert_eq!(pricing::total(&items), 699);
    assert_eq!(pricing::total(&[]), 0);
    assert_eq!(pricing::total(&Vec::from(items.clone())), 699);
    assert_eq!(pricing::find(&items, "cake"), Some(cake()));
    assert_eq!(pricing::find(&items, &String::from("pie")), None);
    assert_eq!(pricing::sum(&[1, 2, 3]), 6);
    assert_eq!(pricing::sum(&[]), 0);
    assert_eq!(pricing::shout("grün"), "GRÜN");
    assert_eq!(pricing::initial("žaba"), Some('ž'));
    assert_eq!(pricing::initial(""), None);
}

#[test]
fn borrowed_results_are_copies() {
    let items = vec![tea(2), cake()];
    let cheapest = pricing::cheapest(&items);
    drop(items);
    assert_eq!(cheapest, Some(cake()));
    assert_eq!(pricing::longest(&["a".to_string(), "abc".to_string()]), "abc");
}

#[test]
fn errors_are_results() {
    assert_eq!(pricing::check(&tea(1)), Ok(()));
    assert_eq!(pricing::check(&tea(101)), Err(Problem::TooMany { name: "tea".into(), count: 101 }));
    assert_eq!(pricing::receipt(vec![], "Shop".into(), false), Ok("Shop".into()));
    assert_eq!(pricing::receipt(vec![cake()], "Shop".into(), true).unwrap(), "Shop\ncake 199 x 1");
    let nameless = Item { name: String::new(), ..tea(1) };
    assert_eq!(pricing::receipt(vec![nameless.clone()], String::new(), true), Err(Problem::Empty));
    assert_eq!(price(&[tea(1), nameless]).unwrap_err().to_string(), "a name is missing");
    assert_eq!(price(&[tea(1)]).unwrap(), 250);
}

#[test]
fn values() {
    assert_eq!(pricing::upper('ä'), 'Ä');
    assert_eq!(pricing::half(5.0), 2.5);
    pricing::nothing();
    assert_eq!(pricing::swap((7, "seven".into())), ("seven".into(), 7));
    assert_eq!(pricing::sizes(), [Size::Small, Size::Large]);
    assert!(Size::Small < Size::Large);
    let size = Size::Large;
    let parcel = pricing::wrap(tea(1), size);
    assert_eq!((&parcel.item, parcel.size, &parcel.r#ref), (&Some(tea(1)), size, &(1, "box".to_string())));
    let outer = Parcel { item: None, inside: Some(Box::new(parcel.clone())), ..parcel };
    assert_eq!(pricing::unwrap(*outer.inside.clone().unwrap()), Some(tea(1)));
    assert_eq!(pricing::unwrap(outer), None);
    assert_eq!(pricing::next_code(Code(7)).0, 8);
}

#[test]
fn types_have_the_usual_traits() {
    assert_eq!(format!("{:?}", Some(tea(2))), "Some(Item { name: \"tea\", cents: 250, count: 2 })");
    assert_eq!(HashSet::from([tea(1), tea(1), tea(2)]).len(), 2);
}

#[test]
fn changes() {
    let mut numbers = vec![1, 2];
    pricing::grow(&mut numbers);
    assert_eq!(numbers, [2, 3, 1]);
    let mut text = String::from("Dear Ada,");
    pricing::sign(&mut text, "Bob");
    assert_eq!(text, "Dear Ada,\nBob");
    let mut item = tea(1);
    pricing::discount(&mut item, 10);
    assert_eq!(item.cents, 225);
    let mut items = vec![tea(1), cake()];
    pricing::restock(&mut items);
    assert_eq!((items[0].count, items[1].count), (2, 2));
    let mut count = 0;
    pricing::count_up(&mut count);
    assert_eq!(count, 1);
}

#[test]
fn functions_go_in() {
    let least = 200;
    assert_eq!(pricing::keep(&[tea(1), cake()], |item| item.cents > least), [tea(1)]);
    let names = ["ada".to_string(), "bob".to_string()];
    assert_eq!(pricing::rename(&names, |name| format!("{name}!")), ["ada!", "bob!"]);
    assert_eq!(pricing::rename(&names, str::to_uppercase), ["ADA", "BOB"]);
    let sum = AtomicU32::new(0);
    pricing::repeat(5, |n| {
        sum.fetch_add(n, Ordering::Relaxed);
    });
    assert_eq!(sum.into_inner(), 10);
}

/// `&mut` in the `.nzi` is an `FnMut`. Without it, what the code inside does changes nothing.
#[test]
fn a_function_may_change_things() {
    let mut names = Vec::new();
    pricing::each(&[tea(2), cake()], |item| names.push(item.name.clone()));
    assert_eq!(names, ["tea", "cake"]);

    let seen = AtomicU32::new(0);
    let shared: &(dyn Fn(u32) + Sync) = &|n| _ = seen.fetch_add(n, Ordering::Relaxed);
    pricing::visit(4, shared);
    assert_eq!((seen.into_inner(), pricing::visits(4)), (6, 4));
}

#[test]
fn all_cores() {
    let numbers: Vec<u64> = (0..100_000).collect();
    let sum: u64 = numbers.iter().map(|n| n * n).sum();
    assert_eq!(pricing::squares(&numbers), sum);

    // Several threads that each share out their work.
    std::thread::scope(|threads| {
        for _ in 0..8 {
            threads.spawn(|| {
                for _ in 0..20 {
                    assert_eq!(pricing::squares(&numbers), sum);
                    assert_eq!(pricing::total(&[tea(4)]), 1000);
                    assert_eq!(pricing::count_words("a b a"), [("a".to_string(), 2), ("b".to_string(), 1)]);
                }
            });
        }
    });
}

#[test]
fn two_crates_at_once() {
    let item = greeting::Item { count: 1 };
    let more = greeting::more(item);
    assert_eq!(greeting::greet("Ada", more), "hello Ada, 2");
    assert_eq!(greeting::Item::default().count, 0);
    assert!(greeting::within(2, more) && !greeting::within(1, more));
    assert_eq!((greeting::join(&[item, more]).count, greeting::race(7)), (3, 7));
    assert_eq!(pricing::total(&[tea(more.count)]), 500);
}

/// Text and lists of numbers cross without a copy, so a call takes no memory.
#[test]
fn borrows_are_not_copied() {
    let numbers: Vec<u64> = (0..1_000_000).collect();
    let before = COUNTED.with_borrow(|bytes| *bytes);
    assert_eq!(pricing::sum(&numbers), 499_999_500_000);
    assert_eq!(COUNTED.with_borrow(|bytes| *bytes), before);
    // What a crate allocates comes from the allocator of this program.
    pricing::shout("a");
    assert!(COUNTED.with_borrow(|bytes| *bytes) > before);
}

thread_local!(static COUNTED: RefCell<usize> = const { RefCell::new(0) });

struct Counting;

#[global_allocator]
static MEMORY: Counting = Counting;

// SAFETY: the system's allocator does it all.
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let _ = COUNTED.try_with(|bytes| *bytes.borrow_mut() += layout.size());
        std::alloc::System.alloc(layout)
    }

    unsafe fn dealloc(&self, start: *mut u8, layout: std::alloc::Layout) {
        std::alloc::System.dealloc(start, layout)
    }
}

#[test]
fn all_that_a_program_can_do() {
    assert_eq!(network::send("žaba"), "žaba");
    assert_eq!(system::argument(1000), None);
    assert_eq!(system::run("rustc", &["--version".to_string()]).unwrap().split(' ').next(), Some("rustc"));
    assert!(system::run("there is no such program", &[]).is_err());
    assert!(system::file_size("Cargo.toml").unwrap() > 0);
    assert!(system::file_size("nothing").is_err());
}
