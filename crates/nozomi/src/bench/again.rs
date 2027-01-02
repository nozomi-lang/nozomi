//! What `--publish` does about a busy computer: it waits before a benchmark,
//! and measures one again if its times can't be trusted.

use super::busy::{self, Moment};
use super::publish::{percent, BUSY};
use std::time::Duration;

const MOST_REPEATS: usize = 5;
const FIRST_LOOK: Duration = Duration::from_secs(1);
const NEXT_LOOK: Duration = Duration::from_secs(5);
const LONGEST_WAIT: Duration = Duration::from_secs(10 * 60);

/// Why a benchmark was measured again. How it did against a rival is never a
/// reason.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    Busy,
    AgainstItself,
}

impl Reason {
    pub const ALL: [Reason; 2] = [Reason::Busy, Reason::AgainstItself];

    /// In the result file.
    pub fn name(self) -> &'static str {
        match self {
            Reason::Busy => "busy",
            Reason::AgainstItself => "against itself",
        }
    }

    pub fn named(name: &str) -> Option<Reason> {
        Reason::ALL.into_iter().find(|reason| reason.name() == name)
    }

    pub fn text(self) -> &'static str {
        match self {
            Reason::Busy => "the computer was busy",
            Reason::AgainstItself => "Nozomi against itself showed a difference",
        }
    }
}

/// The first times that can be trusted, and why there were others before them: `spoiled` says
/// what is wrong with some. A program that fails isn't tried again.
pub fn until_good<T>(
    name: &str,
    mut wait: impl FnMut() -> Result<(), String>,
    mut measure: impl FnMut() -> Result<T, String>,
    spoiled: impl Fn(&T) -> Option<(Reason, String)>,
) -> Result<(Result<T, String>, Vec<Reason>), String> {
    let mut reasons = Vec::new();

    loop {
        wait()?;
        let row = measure();
        let Some((reason, message)) = row.as_ref().ok().and_then(&spoiled) else {
            return Ok((row, reasons));
        };

        if reasons.len() == MOST_REPEATS {
            return Err(format!(
                "stopped here, because `{name}` was measured {} times and never well enough to publish. Nothing in \
                 `benches` was changed. The last time:\n  - {message}",
                MOST_REPEATS + 1
            ));
        }

        reasons.push(reason);
        println!("{name:<16} is measured again, because {} ({} of {MOST_REPEATS})", reason.text(), reasons.len());
    }
}

pub fn wait_until_quiet() -> Result<(), String> {
    let others = |time| {
        let start = Moment::now();
        std::thread::sleep(time);
        start?.used_by_others()
    };
    until_quiet(others, busy::busiest)
}

fn until_quiet(
    mut others: impl FnMut(Duration) -> Option<f64>,
    busiest: impl Fn() -> Option<String>,
) -> Result<(), String> {
    let (mut look, mut waited) = (FIRST_LOOK, Duration::ZERO);

    while let Some(used) = others(look).filter(|used| *used > BUSY) {
        let who = busiest().map_or(String::new(), |name| format!(" The busiest is `{name}`."));
        let state =
            format!("other programs use {}, and {:.0}% is the most that is allowed.{who}", percent(used), BUSY * 100.0);

        if waited >= LONGEST_WAIT {
            return Err(format!(
                "stopped after ten minutes of waiting for a quiet computer: {state} Nothing in `benches` was changed."
            ));
        }

        if waited.as_secs() % 60 == 0 {
            println!("waiting until the computer is quiet: {state}");
        }

        look = NEXT_LOOK;
        waited += look;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::measure::{Runs, Times};
    use super::super::publish::spoiled;
    use super::*;

    fn runs(ms: f64) -> Runs {
        Runs { seconds: vec![ms / 1000.0; 20], ..Runs::default() }
    }

    /// Nozomi takes 10 ms.
    fn times(busy: f64, itself: f64, rival: f64) -> Times {
        Times {
            new: runs(10.0),
            itself: Some(runs(itself)),
            busy: Some(busy),
            tuned: None,
            wrapping: None,
            before: None,
            unchanged: false,
            rivals: vec![("Rust".into(), runs(rival))],
            missing_rivals: vec![],
            output_sha256: String::new(),
            rounds: 20,
        }
    }

    /// Measures these one after the other, and says how often it waited.
    fn measured(all: Vec<Times>) -> (Result<(Result<Times, String>, Vec<Reason>), String>, usize) {
        let (mut all, mut waits) = (all.into_iter(), 0);
        let wait = || {
            waits += 1;
            Ok(())
        };
        let result = until_good("x", wait, || Ok(all.next().unwrap()), |times| spoiled("x", times));
        (result, waits)
    }

    #[test]
    fn a_busy_computer_or_noise_leads_to_another_try() {
        let (result, waits) = measured(vec![times(0.2, 10.0, 9.0), times(0.0, 20.0, 9.0), times(0.0, 10.0, 8.0)]);
        let (good, reasons) = result.unwrap();
        assert_eq!(reasons, [Reason::Busy, Reason::AgainstItself]);
        assert_eq!(good.unwrap().rivals[0].1.median(), 0.008);
        assert_eq!(waits, 3);
    }

    #[test]
    fn how_nozomi_did_against_a_rival_never_leads_to_another_try() {
        for rival in [0.01, 5.0, 9.9, 10.0, 10.1, 20.0, 1e4] {
            let (result, _) = measured(vec![times(0.0, 10.0, rival)]);
            assert_eq!(result.unwrap().1, [], "{rival}");

            let (result, _) = measured(vec![times(0.2, 10.0, rival), times(0.0, 10.0, 10.0)]);
            assert_eq!(result.unwrap().1, [Reason::Busy], "{rival}");
        }
    }

    #[test]
    fn it_gives_up_after_five_repeats() {
        let busy = |n| (0..n).map(|_| times(0.2, 10.0, 9.0)).collect::<Vec<_>>();
        let (result, _) = measured(busy(5).into_iter().chain([times(0.0, 10.0, 9.0)]).collect());
        assert_eq!(result.unwrap().1.len(), 5);

        let (result, waits) = measured(busy(6));
        let message = result.err().unwrap();
        assert!(message.contains("used 20% of the processors") && message.contains("6 times"), "{message}");
        assert_eq!(waits, 6);
    }

    #[test]
    fn a_program_that_fails_is_not_tried_again() {
        let mut runs = 0;
        let (row, reasons) = until_good(
            "x",
            || Ok(()),
            || {
                runs += 1;
                Err("crashed".into())
            },
            |times| spoiled("x", times),
        )
        .unwrap();
        assert_eq!((row.err().as_deref(), reasons.len(), runs), (Some("crashed"), 0, 1));
    }

    #[test]
    fn it_waits_until_the_others_are_done() {
        let mut others = [0.5, 0.3, 0.11, 0.1].into_iter();
        until_quiet(|_| others.next(), || None).unwrap();
        assert_eq!(others.next(), None);
        // A system that doesn't say it.
        until_quiet(|_| None, || None).unwrap();
    }

    #[test]
    fn it_does_not_wait_longer_than_ten_minutes() {
        let mut waited = Duration::ZERO;
        let others = |time| {
            waited += time;
            Some(0.5)
        };
        let message = until_quiet(others, || Some("indexer".into())).unwrap_err();
        assert!(message.contains("50% of the processors") && message.contains("`indexer`"), "{message}");
        assert_eq!(waited, LONGEST_WAIT + FIRST_LOOK);
    }
}
