//! Luck: where a hot loop is in the file of a program can change its speed by up to 1.3x,
//! although the loop is the same. Any change of the program can move it. So a small difference
//! from an older program isn't believed before both raced at several places.
//!
//! This says how much of a difference is luck. It doesn't make a loop fast at every place.

use super::measure::{abba_schedule, median, once, Change, Program, SMALL};
use std::time::Duration;

/// How many instructions come before the program. On ARM each has 4 bytes, so these are different
/// places in a block of 64. Half of them are odd, since some loops care only about that.
pub const PLACES: [usize; 8] = [0, 1, 3, 4, 6, 9, 10, 15];
/// The best and the worst place of `spectral_norm` are 1.3x apart on an M4.
const MOST_LUCK: f64 = 1.35;
const TIME: Duration = Duration::from_secs(4);
const LEAST_ROUNDS: usize = 4;
const MOST_ROUNDS: usize = 12;

/// Is it worth a race at several places?
pub fn may_be_luck(change: &Change) -> bool {
    matches!(change, Change::Slower(times) | Change::Faster(times) if *times <= MOST_LUCK)
}

/// The seconds of a program at each place, from the fastest to the slowest.
pub struct Places(Vec<f64>);

impl Places {
    pub fn middle(&self) -> f64 {
        median(&mut self.0.clone())
    }

    pub fn text(&self) -> String {
        let ms = |seconds: f64| format!("{:.1}", seconds * 1000.0);

        match &self.0[..] {
            [one] => format!("{} ms at the only place", ms(*one)),
            [first, .., last] => format!(
                "{} ms in the middle of {} places, from {} to {} ms",
                ms(self.middle()),
                self.0.len(),
                ms(*first),
                ms(*last)
            ),
            [] => String::new(),
        }
    }
}

/// Whether a difference goes away once the programs aren't at one place only.
pub fn was_luck(new: &Places, before: &Places) -> bool {
    let ratio = new.middle() / before.middle();
    (1.0 / (1.0 + SMALL)..=1.0 + SMALL).contains(&ratio)
}

/// Each list has one program at several places. All of them run in turns.
pub fn race(all: &[Vec<Program>]) -> Result<Vec<Places>, String> {
    let programs: Vec<&Program> = all.iter().flatten().collect();
    let mut round = Duration::ZERO;

    // The first run of a file is slower: the system checks it.
    for program in &programs {
        round += once(program)?.0;
    }

    let rounds = (TIME.as_secs_f64() / round.as_secs_f64().max(1e-6)) as usize;
    let mut times = vec![Vec::new(); programs.len()];

    for at in abba_schedule(programs.len(), rounds.clamp(LEAST_ROUNDS, MOST_ROUNDS)).into_iter().flatten() {
        times[at].push(once(programs[at])?.0.as_secs_f64());
    }

    let mut middles = times.iter_mut().map(|times| median(times));
    Ok(all
        .iter()
        .map(|places| {
            let mut places: Vec<f64> = middles.by_ref().take(places.len()).collect();
            places.sort_unstable_by(f64::total_cmp);
            Places(places)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `life` in issue #293, in milliseconds.
    #[test]
    fn one_unlucky_place_is_no_loss() {
        let before = Places(vec![17.6, 17.6, 17.7, 17.7, 17.8, 17.8, 17.9, 17.9]);
        let after = Places(vec![17.4, 17.5, 17.6, 17.8, 17.9, 18.1, 18.4, 19.9]);
        assert!(was_luck(&after, &before));
        // An older compiler can't move its programs.
        assert!(was_luck(&after, &Places(vec![17.6])));
    }

    #[test]
    fn a_program_that_is_slower_everywhere_had_no_bad_luck() {
        let before = Places(vec![10.0, 10.1, 10.2, 11.0]);
        assert!(!was_luck(&Places(vec![10.8, 10.9, 11.1, 11.9]), &before));
        assert!(!was_luck(&Places(vec![9.0, 9.1, 9.3, 10.1]), &before));
    }

    #[test]
    fn only_small_differences_race_again() {
        assert!(may_be_luck(&Change::Slower(1.13)));
        assert!(may_be_luck(&Change::Faster(1.05)));
        assert!(!may_be_luck(&Change::Same));
        assert!(!may_be_luck(&Change::Slower(2.0)));
    }

    #[test]
    fn half_of_the_places_are_odd_and_none_is_there_twice() {
        assert_eq!(PLACES.iter().filter(|place| *place % 2 == 1).count(), PLACES.len() / 2);
        assert!(PLACES.is_sorted_by(|a, b| a < b) && PLACES[PLACES.len() - 1] < 16);
    }

    #[test]
    fn the_places_are_shown_from_the_fastest_to_the_slowest() {
        let places = Places(vec![0.0174, 0.0176, 0.0199]);
        assert_eq!(places.text(), "17.6 ms in the middle of 3 places, from 17.4 to 19.9 ms");
        assert_eq!(Places(vec![0.02]).text(), "20.0 ms at the only place");
    }
}
