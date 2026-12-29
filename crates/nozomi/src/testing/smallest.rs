//! Makes the input of a failed `Test.check` smaller.
//!
//! `std/test.nz` writes down every number that an input is made of. The test runs again
//! with fewer or smaller numbers, for as long as it still fails.

use std::ops::Range;
use std::time::{Duration, Instant};

const MARK: &str = "\u{1}tape ";
const LONGEST: Duration = Duration::from_secs(10);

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
pub fn explained(said: String, seed: &Seed, run: impl Fn(&str, Instant) -> Result<(), String>) -> String {
    let Some(first) = read(&said) else { return said };
    let check = first.input.check;
    let attempt = |tape: &[u64], until: Instant| {
        let tape: String = tape.iter().map(|n| format!(" {n}")).collect();
        read(&run(&format!("1 {} {check}{tape}", seed.number), until).err()?)
    };

    let until = Instant::now() + LONGEST;
    let (heading, found) = match attempt(&first.input.tape, until) {
        // Only this one says no more than what belongs to its input.
        Some(again) => match smallest(again, until, attempt) {
            (found, true) => ("the smallest input found:", found),
            (found, false) => ("the smallest input found in 10 seconds:", found),
        },
        None => ("it failed with this input, but not a second time:", first),
    };

    let shown: String = found.input.shown.iter().map(|value| format!("  {value}\n")).collect();
    let heading = if shown.is_empty() { String::new() } else { format!("{heading}\n") };
    format!("{}{heading}{shown}{}", found.said, seed.again())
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
    until: Instant,
}

/// The smallest failure, and whether there was enough time to look for it.
fn smallest(first: Failure, until: Instant, attempt: impl Fn(&[u64], Instant) -> Option<Failure>) -> (Failure, bool) {
    let mut search = Search { best: first, attempt, until };

    loop {
        let before = search.best.input.tape.clone();
        search.leave_out_items();
        search.lower_numbers();
        search.move_to_later_numbers();

        if search.is_late() || search.best.input.tape == before {
            let is_done = !search.is_late();
            return (search.best, is_done);
        }
    }
}

impl<F: Fn(&[u64], Instant) -> Option<Failure>> Search<F> {
    fn is_late(&self) -> bool {
        Instant::now() >= self.until
    }

    /// Does it still fail with this tape, and with less of it than before?
    fn fails_with(&mut self, tape: Vec<u64>) -> bool {
        if self.is_late() {
            return false;
        }

        let Some(found) = (self.attempt)(&tape, self.until) else { return false };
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
    fn lower_numbers(&mut self) {
        let mut at = 0;

        while let Some(&number) = self.best.input.tape.get(at) {
            let (mut passes, mut fails) = (0, number);
            let mut next: u64 = 0;

            // 0, 1, 2, 4 and so on, until one fails.
            while next < fails && !self.fails_lower(at, fails, next) {
                passes = next;
                next = next.saturating_mul(2).max(1);
            }

            fails = fails.min(next);

            // Then the numbers between the last two.
            while fails - passes > 1 {
                let middle = passes + (fails - passes) / 2;
                *if self.fails_lower(at, fails, middle) { &mut fails } else { &mut passes } = middle;
            }

            at += 1;
        }
    }

    /// If only a sum matters, a number gets lower only while another one gets higher.
    fn move_to_later_numbers(&mut self) {
        let mut at = 0;

        while at < self.best.input.tape.len() {
            let is_later = |(i, n): (usize, &u64)| (i > at && *n > 0).then_some(i);
            let later: Vec<usize> = self.best.input.tape.iter().enumerate().filter_map(is_later).take(3).collect();

            for to in later {
                // Twice as much each time, for as long as it still fails.
                let mut amount = 1;

                while amount > 0 {
                    amount = if self.fails_moved(at, to, amount) { amount.saturating_mul(2) } else { amount / 2 };
                }
            }

            at += 1;
        }
    }

    fn fails_moved(&mut self, from: usize, to: usize, amount: u64) -> bool {
        let mut tape = self.best.input.tape.clone();
        let (Some(&lower), Some(&higher)) = (tape.get(from), tape.get(to)) else { return false };
        let (Some(lower), Some(higher)) = (lower.checked_sub(amount), higher.checked_add(amount)) else { return false };
        (tape[from], tape[to]) = (lower, higher);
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
        let until = Instant::now() + LONGEST;
        let has_two = |tape: &[u64], _| (tape.iter().filter(|n| **n >= 40).count() >= 2).then(|| noted(tape));
        let (found, is_done) = smallest(noted(&[3, 90, 0, 41, 77, 1]), until, has_two);
        assert_eq!((found.input.shown, is_done), (vec!["[40, 40]".to_string()], true));
    }

    #[test]
    fn it_says_when_the_time_is_up() {
        let tries = Cell::new(0);
        let last_is_slow = |tape: &[u64], until: Instant| {
            tries.set(tries.get() + 1);
            if tries.get() == 20 {
                std::thread::sleep(until.saturating_duration_since(Instant::now()));
            }
            (tape.len() >= 10).then(|| noted(tape))
        };
        let until = Instant::now() + Duration::from_millis(500);
        let (found, is_done) = smallest(noted(&[900; 50]), until, last_is_slow);
        assert!(!is_done && found.input.tape.len() < 50);
        assert_eq!(tries.get(), 20);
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
