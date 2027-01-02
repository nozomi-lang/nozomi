//! Rust that waits for functions of a crate from Nozomi, with Tokio.

use std::future::Future;
use std::time::Duration;
use teas::{Cup, Pot};
use tokio::sync::Notify;

fn texts(all: &[&str]) -> Vec<String> {
    all.iter().map(|text| text.to_string()).collect()
}

fn cups(count: usize) -> Vec<Cup> {
    (0..count).map(|i| Cup { name: format!("cup {i}"), is_clean: false }).collect()
}

fn clean(cups: &[Cup]) -> usize {
    cups.iter().filter(|cup| cup.is_clean).count()
}

#[tokio::test]
async fn rust_awaits_it() {
    assert_eq!(teas::price("mint").await.unwrap(), 400);
    assert_eq!(teas::price("").await.unwrap_err().to_string(), "a tea without a name");
    assert_eq!(teas::greet().await, "hello");
    assert_eq!(teas::longest(&texts(&["mint", "oolong", "sage"])).await.as_deref(), Some("oolong"));
    assert_eq!(teas::both("oolong", "mint").await.unwrap(), 1000);
    assert_eq!(teas::both("oolong", "").await.unwrap_err().to_string(), "a tea without a name");
    assert_eq!(teas::first("mint").await.unwrap(), 400);
    let (short, long) = (Duration::from_millis(5), Duration::from_secs(60));
    assert_eq!(teas::in_time(short, long).await, "done");
    assert_eq!(teas::in_time(long, short).await, "too late");
    assert_eq!(teas::while_busy(short).await, "brewed");
}

#[tokio::test]
async fn it_changes_what_rust_lends() {
    let mut left = vec![];
    assert_eq!(teas::order(&texts(&["mint", "sage"]), &mut left).await.unwrap(), 800);
    assert_eq!(left, ["mint is taken", "sage is taken"]);

    let mut pot = Pot { cups: 5 };
    assert_eq!(pot.pour(3).await, 2);
    assert_eq!((pot.is_empty().await, pot.pour(2).await, pot.is_empty().await), (false, 0, true));
}

#[tokio::test]
async fn it_calls_functions_of_rust() {
    let (names, mut told) = (texts(&["mint", "oolong", "sage"]), 0);
    let found = tokio::spawn(async move { (teas::pick(&names, |name| name.len() == 4, |_| told += 1).await, told) });
    assert_eq!(found.await.unwrap(), (texts(&["mint", "sage"]), 3));
}

/// Two at once on one thread, and many on several.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_runs_on_any_thread() {
    let (a, b) = tokio::join!(teas::price("mint"), teas::price("oolong"));
    assert_eq!((a.unwrap(), b.unwrap()), (400, 600));

    let tasks: Vec<_> = (0..200)
        .map(|n| {
            let name = "x".repeat(n);
            tokio::spawn(async move { teas::price(&name).await })
        })
        .collect();

    for (n, task) in tasks.into_iter().enumerate() {
        assert_eq!(task.await.unwrap().ok(), (n > 0).then_some(n as u64 * 100));
    }
}

/// What it did up to there stays done, and nothing after that happens.
#[tokio::test]
async fn it_ends_where_it_waits() {
    let (mut all, done) = (cups(3), Notify::new());
    done.notify_one();
    let short = Duration::from_millis(50);
    assert!(tokio::time::timeout(short, teas::tidy(&mut all, &done)).await.is_err());
    assert_eq!((all.len(), clean(&all)), (3, 2));
    assert_eq!(all[2].name, "cup 2");

    // One that never starts changes nothing.
    let mut all = cups(3);
    drop(teas::tidy(&mut all, &done));
    assert_eq!((all.len(), clean(&all)), (3, 0));
}

#[tokio::test]
async fn a_panic_is_one_of_the_task() {
    let failed = tokio::spawn(async { Pot { cups: 1 }.pour(2).await }).await.unwrap_err();
    let said = failed.into_panic().downcast::<String>().unwrap();
    assert!(said.starts_with("the result of `-` is below 0"), "{said}");
}

/// The time that the failed one had doesn't count for what runs on its thread after it.
#[tokio::test]
async fn a_panic_leaves_no_deadline() {
    let short = Duration::from_millis(50);
    let failed = tokio::spawn(teas::spill(2, short)).await.unwrap_err();
    assert!(failed.is_panic());
    tokio::time::sleep(short).await;
    assert_eq!(teas::price("mint").await.unwrap(), 400);
    assert_eq!(teas::in_time(Duration::from_millis(5), Duration::from_secs(60)).await, "done");
    let longest = tokio::time::timeout(Duration::from_secs(20), async { teas::longest(&texts(&["mint"])).await });
    assert_eq!(longest.await.unwrap().as_deref(), Some("mint"));
}

#[tokio::test]
async fn a_function_that_hands_on_a_future_is_awaited() {
    assert_eq!(teas::asked("mint").await.unwrap(), 400);
    assert_eq!(teas::twice("mint").await.unwrap(), 800);
    assert!(teas::twice("").await.is_err());
}

#[tokio::test]
async fn the_timeout_of_tokio_takes_a_future_of_nozomi() {
    let (short, long) = (Duration::from_millis(5), Duration::from_secs(20));
    assert!(teas::limited(short, long).await);
    assert!(!teas::limited(long, short).await);
}

#[tokio::test]
async fn a_pause_can_have_an_error() {
    let paused: Result<(), teas::Stopped> = teas::pause(Duration::from_millis(1)).await;
    assert!(paused.is_ok());
}

/// Without a Tokio that runs, nothing would wake it.
#[test]
fn it_says_that_it_needs_tokio() {
    let mut work = Box::pin(teas::price("mint"));
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    let work = std::panic::AssertUnwindSafe(|| work.as_mut().poll(&mut context));
    let said = std::panic::catch_unwind(work).unwrap_err().downcast::<String>().unwrap();
    assert_eq!(
        *said,
        "`Time.sleep` and `within` need the clock of Tokio here, and none runs: await this in a task of Tokio"
    );
}

#[test]
fn threads_of_the_crate_wait_with_a_tokio_of_its_own() {
    assert_eq!(teas::brew_all(&[3, 4, 5]), 12);
}
