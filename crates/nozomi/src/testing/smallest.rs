//! Makes the input of a failed `Test.check` smaller.
//!
//! `std/test.nz` writes down every number that an input is made of. The test runs again
//! with fewer or smaller numbers, for as long as it still fails.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::time::{Duration, Instant};

const MARK: &str = "\u{1}tape ";
const LONGEST: Duration = Duration::from_secs(10);
/// How often to try it at most, instead of a time, so that the tests of `nozomi test` give the same
/// on a busy computer.
const TRIES: &str = "NOZOMI_TRIES";

/// When to stop looking for a smaller input.
#[derive(Clone, Copy)]
enum Limit {
    Time(Instant),
    Tries(usize),
}

/// What `Test.check` notes about the input that it stopped with.
#[derive(Clone, Default)]
struct Input {
    /// The number of the check in its test.
    check: u64,
    tape: Vec<u64>,
    /// The part of the tape for each item of a Vector and each character of a text.
    items: Vec<Range<usize>>,
    shown: Vec<String>,
}

struct Failure {
    said: String,
    input: Input,
}

/// How to get the same inputs again.
pub struct Seed {
    pub number: u32,
    /// The `nozomi test …` with it.
    pub command: String,
}

/// What to show for a test that failed. `run` does what it is asked for until then, and
/// gives what the test said if it fails.
pub fn explained(said: String, seed: &Seed, run: impl Fn(&str, Option<Instant>) -> Result<(), String>) -> String {
    let Some(first) = read(&said) else { return said };
    let check = first.input.check;
    let attempt = |tape: &[u64], until: Option<Instant>| {
        let tape: String = tape.iter().map(|n| format!(" {n}")).collect();
        read(&run(&format!("1 {} {check}{tape}", seed.number), until).err()?)
    };

    let tries = std::env::var(TRIES).ok().and_then(|tries| tries.parse().ok());
    let limit = tries.map_or_else(|| Limit::Time(Instant::now() + LONGEST), Limit::Tries);
    let (heading, found) = match attempt(&first.input.tape, limit.until()) {
        // Only this one says no more than what belongs to its input.
        Some(again) => match smallest(again, limit, attempt) {
            (found, true) => ("the smallest input found:".into(), found),
            (found, false) => (format!("the smallest input found in {limit}:"), found),
        },
        None => ("it failed with this input, but not a second time:".into(), first),
    };

    let shown: String = found.input.shown.iter().map(|value| format!("  {value}\n")).collect();
    let heading = if shown.is_empty() { String::new() } else { format!("{heading}\n") };
    format!("{}{heading}{shown}{}", found.said, seed.again())
}

impl Limit {
    /// When to stop a test that still runs.
    fn until(self) -> Option<Instant> {
        match self {
            Limit::Time(until) => Some(until),
            Limit::Tries(_) => None,
        }
    }
}

impl std::fmt::Display for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Limit::Time(_) => write!(f, "{} seconds", LONGEST.as_secs()),
            Limit::Tries(most) => write!(f, "{most} tries"),
        }
    }
}

impl Seed {
    pub fn again(&self) -> String {
        format!("to run it again: `{}`\n", self.command)
    }
}

fn read(said: &str) -> Option<Failure> {
    let (said, note) = said.rsplit_once(MARK)?;
    let mut lines = note.lines();
    let mut input = Input { check: lines.next()?.parse().ok()?, ..Input::default() };
    let mut open = Vec::new();

    for line in lines {
        match line {
            "(" => {
                open.push(input.items.len());
                input.items.push(input.tape.len()..usize::MAX);
            }
            ")" => input.items[open.pop()?].end = input.tape.len(),
            _ => match line.strip_prefix('=') {
                Some(value) => input.shown.push(value.into()),
                None => input.tape.push(line.parse().ok()?),
            },
        }
    }

    // It stopped inside of these.
    open.into_iter().for_each(|i| input.items[i].end = input.tape.len());
    Some(Failure { said: said.into(), input })
}

struct Search<F> {
    best: Failure,
    attempt: F,
    limit: Limit,
    /// The tapes that it was run with, as their hashes. The same one again would tell nothing new.
    tried: HashSet<u64>,
}

/// The smallest failure, and whether it was found before the limit.
fn smallest(
    first: Failure,
    limit: Limit,
    attempt: impl Fn(&[u64], Option<Instant>) -> Option<Failure>,
) -> (Failure, bool) {
    let mut search = Search { best: first, attempt, limit, tried: HashSet::new() };

    for round in 0.. {
        let before = search.best.input.tape.clone();
        search.leave_out_items();
        search.lower_numbers(round == 0);
        search.move_to_later_numbers();

        if search.is_late() || search.best.input.tape == before {
            break;
        }
    }

    let is_done = !search.is_late();
    (search.best, is_done)
}

impl<F: Fn(&[u64], Option<Instant>) -> Option<Failure>> Search<F> {
    fn is_late(&self) -> bool {
        match self.limit {
            Limit::Time(until) => Instant::now() >= until,
            Limit::Tries(most) => self.tried.len() >= most,
        }
    }

    /// Does it still fail with this tape, and with less of it than before?
    fn fails_with(&mut self, tape: Vec<u64>) -> bool {
        let mut hasher = DefaultHasher::new();
        tape.hash(&mut hasher);

        if self.is_late() || !self.tried.insert(hasher.finish()) {
            return false;
        }

        let Some(found) = (self.attempt)(&tape, self.limit.until()) else { return false };
        let size = |f: &Failure| (f.input.tape.len(), f.input.tape.clone());
        // What fails after the time is up may only have been stopped.
        let is_better = !self.is_late() && size(&found) < size(&self.best);

        if is_better {
            self.best = found;
        }

        is_better
    }

    /// Many items at once, then fewer.
    fn leave_out_items(&mut self) {
        let mut count = self.best.input.items.len();

        while count > 0 {
            let mut at = 0;

            while let Some(items) = self.best.input.items.get(at..at + count) {
                let end = items.iter().map(|item| item.end).max().unwrap_or(0);
                let mut tape = self.best.input.tape.clone();
                tape.drain(items[0].start..end);

                if !self.fails_with(tape) {
                    at += count;
                }
            }

            count /= 2;
        }
    }

    /// Zero where that is enough, or else the smallest that still fails.
    fn lower_numbers(&mut self, is_first: bool) {
        let mut at = 0;

        while let Some(&number) = self.best.input.tape.get(at) {
            let mut lowest = number;
            let mut fails_with = |search: &mut Self, next| {
                let is_lower = search.fails_lower(at, lowest, next);
                lowest = if is_lower { next } else { lowest };
                is_lower
            };

            // Later it mostly is the smallest already.
            if is_first || number > 0 && (fails_with(self, 0) || fails_with(self, number - 1)) {
                self.lower(self.best.input.tape.get(at).copied().unwrap_or(0), fails_with);
            }

            at += 1;
        }
    }

    /// Looks for the smallest number below `high` that `fails` too.
    fn lower(&mut self, high: u64, mut fails_with: impl FnMut(&mut Self, u64) -> bool) {
        let (mut passes, mut fails) = (0, high);
        let mut next: u64 = 0;

        // 0, 1, 2, 4 and so on, until one fails.
        while next < fails && !fails_with(self, next) {
            passes = next;
            next = next.saturating_mul(2).max(1);
        }

        fails = fails.min(next);

        // Then the numbers between the last two.
        while fails - passes > 1 {
            let middle = passes + (fails - passes) / 2;
            *if fails_with(self, middle) { &mut fails } else { &mut passes } = middle;
        }
    }

    /// If only a sum matters, a number gets lower only while another one gets higher.
    fn move_to_later_numbers(&mut self) {
        let mut at = 0;

        while at < self.best.input.tape.len() {
            let is_later = |(i, n): (usize, &u64)| (i > at && *n > 0).then_some(i);
            let later: Vec<usize> = self.best.input.tape.iter().enumerate().filter_map(is_later).take(3).collect();

            for to in later {
                let number = self.best.input.tape.get(at).copied().unwrap_or(0);

                // Mostly not even one can move.
                if number > 0 && self.fails_moved(at, to, number - 1) {
                    self.lower(number - 1, |search, next| search.fails_moved(at, to, next));
                }
            }

            at += 1;
        }
    }

    /// With this lower number, and what is gone from it in a later one.
    fn fails_moved(&mut self, from: usize, to: usize, next: u64) -> bool {
        let mut tape = self.best.input.tape.clone();
        let (Some(&lower), Some(&higher)) = (tape.get(from), tape.get(to)) else { return false };
        let Some(higher) = lower.checked_sub(next).and_then(|moved| higher.checked_add(moved)) else { return false };
        (tape[from], tape[to]) = (next, higher);
        self.fails_with(tape)
    }

    /// With this number instead, or if all that are equal to it change with it.
    fn fails_lower(&mut self, at: usize, high: u64, next: u64) -> bool {
        let tape = self.best.input.tape.clone();
        let mut one = tape.clone();
        one[at] = next;
        let is_alone = tape.iter().filter(|n| **n == high).count() == 1;
        self.fails_with(one)
            || !is_alone && self.fails_with(tape.iter().map(|n| if *n == high { next } else { *n }).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn noted(tape: &[u64]) -> Failure {
        let note: String = tape.iter().map(|n| format!("(\n{n}\n)\n")).collect();
        read(&format!("error\n{MARK}0\n{note}={tape:?}\n")).unwrap()
    }

    #[test]
    fn it_looks_until_nothing_is_smaller() {
        let limit = Limit::Tries(1000);
        let has_two = |tape: &[u64], _| (tape.iter().filter(|n| **n >= 40).count() >= 2).then(|| noted(tape));
        let (found, is_done) = smallest(noted(&[3, 90, 0, 41, 77, 1]), limit, has_two);
        assert_eq!((found.input.shown, is_done), (vec!["[40, 40]".to_string()], true));
    }

    /// Two numbers whose sum is too large for a `u32`, as in `gen.vector (fun g -> g.u32)`.
    #[test]
    fn a_sum_moves_to_the_last_number_in_a_few_tries() {
        let tries = Cell::new(0);
        let is_too_large = |tape: &[u64], _| {
            tries.set(tries.get() + 1);
            let tape: Vec<u64> = tape.iter().map(|n| *n.min(&0xffff_ffff)).collect();
            (tape.iter().sum::<u64>() > 0xffff_ffff).then(|| noted(&tape))
        };
        let limit = Limit::Tries(1000);
        let (found, is_done) = smallest(noted(&[4227858425, 67108871]), limit, is_too_large);
        assert_eq!((found.input.shown, is_done), (vec!["[1, 4294967295]".to_string()], true));
        assert!(tries.get() < 150, "{}", tries.get());
    }

    #[test]
    fn it_says_when_the_time_is_up() {
        let tries = Cell::new(0);
        let last_is_slow = |tape: &[u64], until: Option<Instant>| {
            tries.set(tries.get() + 1);
            if tries.get() == 20 {
                std::thread::sleep(until.unwrap().saturating_duration_since(Instant::now()));
            }
            (tape.len() >= 10).then(|| noted(tape))
        };
        let limit = Limit::Time(Instant::now() + Duration::from_millis(500));
        let (found, is_done) = smallest(noted(&[900; 50]), limit, last_is_slow);
        assert!(!is_done && found.input.tape.len() < 50);
        assert_eq!(tries.get(), 20);
    }

    #[test]
    fn a_number_of_tries_is_the_same_on_every_computer() {
        let is_large = |tape: &[u64], until: Option<Instant>| {
            assert_eq!(until, None);
            (tape.len() >= 10).then(|| noted(tape))
        };
        let look = |most| smallest(noted(&[900; 50]), Limit::Tries(most), is_large);
        let (found, is_done) = look(3);
        assert!(!is_done && found.input.tape.len() < 50);
        assert_eq!(found.input.tape, look(3).0.input.tape);
        assert_eq!(look(1000).0.input.tape, [0; 10]);
        assert_eq!(Limit::Tries(3).to_string(), "3 tries");
    }

    #[test]
    fn a_test_that_only_fails_once() {
        let first = format!("error\n{MARK}2\n(\n1\n5\n)\n=[5]\n");
        let seed = Seed { number: 9, command: "nozomi test sums --seed 9".into() };
        let said = explained(first, &seed, |asked, _| {
            assert_eq!(asked, "1 9 2 1 5");
            Ok(())
        });
        assert_eq!(
            said,
            "error\nit failed with this input, but not a second time:\n  [5]\n\
             to run it again: `nozomi test sums --seed 9`\n"
        );
    }
}
