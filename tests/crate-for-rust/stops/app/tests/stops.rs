//! A panic in a crate from Nozomi can be caught, wherever it happens. Miri runs this too.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard, Once};
use touchy::{alive, step, stop_after, Touchy};

/// `touchy` counts for the whole process, also when a value is dropped. So one test runs at a
/// time, and takes this before it makes a value.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    // Thousands of lines would hide the others.
    static QUIET: Once = Once::new();
    QUIET.call_once(|| {
        let show = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            if panic.payload().downcast_ref::<&str>() != Some(&"touched") {
                show(panic);
            }
        }));
    });
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a panic says.
fn caught<T>(job: impl FnOnce() -> T) -> String {
    let Err(panic) = catch_unwind(AssertUnwindSafe(job)) else { panic!("it should panic") };

    match panic.downcast::<String>() {
        Ok(text) => *text,
        Err(panic) => panic.downcast_ref::<&str>().unwrap().to_string(),
    }
}

/// Runs the job, and stops it after the first step, then after the second, up to its end.
fn at_each_step<T>(mut job: impl FnMut() -> T) {
    for steps in 0.. {
        stop_after(steps);
        let result = catch_unwind(AssertUnwindSafe(&mut job));
        stop_after(-1);

        match result {
            Err(panic) => assert_eq!(panic.downcast_ref::<&str>(), Some(&"touched")),
            Ok(_) => return assert!(steps > 5, "nothing was touched"),
        }
    }
}

fn items() -> Vec<Touchy> {
    [3, 1, 2, 1].map(Touchy::new).into()
}

#[test]
fn vectors() {
    let _alone = alone();
    let items = items();
    at_each_step(|| stops::vectors(&items));
    at_each_step(|| stops::sorting(&items));
    at_each_step(|| stops::chains(&items));
}

#[test]
fn maps() {
    let _alone = alone();
    let items = items();
    at_each_step(|| stops::maps(&items));
}

#[test]
fn map_loops_and_sets() {
    let _alone = alone();
    let items = items();
    at_each_step(|| stops::map_loops(&items));
    at_each_step(|| stops::sets(&items));
}

#[test]
fn the_library() {
    let _alone = alone();
    let items = items();
    at_each_step(|| stops::library(&items));
}

/// No value that a function of Rust carries goes twice, wherever it stops. Some may stay, as a copy
/// of a list that stops halfway doesn't free the ones it has.
#[test]
fn values_that_are_carried() {
    let _alone = alone();
    let items = items();
    let mut before = alive();
    at_each_step(|| {
        assert!(alive() >= before);
        before = alive();
        stops::carried(&items)
    });
    assert_eq!(alive(), before);
}

#[test]
fn texts() {
    let _alone = alone();
    let items = items();
    at_each_step(|| stops::texts(&items));
}

#[test]
fn threads_that_share_a_map() {
    let _alone = alone();
    at_each_step(|| stops::shared());
}

#[test]
fn functions_that_stop() {
    let _alone = alone();
    let numbers = |items: Vec<Touchy>| items.iter().map(Touchy::number).collect::<Vec<_>>();

    at_each_step(|| {
        let kept = stops::keep(items(), |item| {
            step();
            item.number() < 3
        });
        assert_eq!(numbers(kept), [1, 2, 1]);
        let sorted = stops::sort_by(items(), |item| {
            step();
            item.number()
        });
        assert_eq!(numbers(sorted), [1, 1, 2, 3]);
    });
}

#[test]
fn what_was_changed_stays() {
    let _alone = alone();
    let mut names = vec!["old".to_string()];
    let said =
        caught(|| stops::fill(&mut names, |i| if i < 2 { format!("name {i}") } else { panic!("no name for {i}") }));
    assert_eq!(said, "no name for 2");
    assert_eq!(names, ["old", "name 0", "name 1"]);

    let (mut text, mut lines) = ("a".to_string(), vec![]);
    let said = caught(|| stops::write(&mut text, &mut lines));
    assert_eq!(said, "index 1 is out of bounds for length 1\n --> stops.nz:151:15");
    assert_eq!((&*text, &lines[..]), ("a žaba", &["a žaba".to_string()][..]));
}

/// The program changes 256 numbers at a time, but nobody can see that.
#[test]
fn numbers_change_up_to_the_one_that_stops() {
    let _alone = alone();

    for place in [0, 5, 255, 256, 511, 600, 5000] {
        let mut numbers = vec![1; place + 300];
        numbers[place] = 715_827_883;
        numbers[place + 1] = -715_827_882;
        let mut expected = numbers.clone();
        expected[..place].fill(4);

        let said = caught(|| stops::triple(&mut numbers));
        assert!(said.starts_with("the result of `*` doesn't fit"), "{said}");
        assert_eq!(numbers, expected, "{place}");

        numbers[place] = 715_827_882;
        stops::triple(&mut numbers);
        assert_eq!(numbers[place..place + 3], [i32::MAX, -2_147_483_645, 4]);
    }
}

/// The threads of a `par for` are still there afterwards.
#[test]
fn all_cores() {
    let _alone = alone();
    let numbers: Vec<u64> = (0..100).collect();

    for _ in 0..5 {
        let said = caught(|| stops::on_all_cores(&numbers, 50));
        assert!(said.starts_with("this isn't true: `n <= most`") && said.ends_with(" --> stops.nz:157:12"), "{said}");
        assert_eq!(stops::on_all_cores(&numbers, 100), 4950);
    }
}

/// Tasks borrow from each other, so a panic can't leave them: it ends the process, which
/// is another one here.
#[test]
#[cfg(not(miri))]
fn tasks() {
    assert_eq!(stops::wait_for(&[1, 2, 3], 3), 6);

    if std::env::var_os("STOP").is_some() {
        let _ = catch_unwind(|| stops::wait_for(&[1, 2, 3], 2));
        println!("still here");
        return;
    }

    let itself = std::env::current_exe().unwrap();
    let out = std::process::Command::new(itself).args(["tasks", "--nocapture"]).env("STOP", "1").output().unwrap();
    let (printed, said) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success() && !printed.contains("still here"), "{printed}");
    assert!(said.contains("this isn't true: `n <= most`"), "{said}");
    assert!(said.contains("error: this can't be caught, because it happened while tasks were running"), "{said}");
}
