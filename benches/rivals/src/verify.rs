//! `benches/verify.nz` with a set, a queue, and the way to each state.

use crate::Race;
use hashbrown::HashSet;
use std::collections::VecDeque;
use std::hash::Hash;

const ROOM: u32 = 31;

pub fn races() -> Vec<Race> {
    vec![("verify", "hashbrown", line)]
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Line {
    first: u32,
    second: u32,
    third: u32,
    fourth: u32,
}

#[derive(Debug)]
enum Action {
    Arrive,
    ToSecond,
    ToThird,
    ToFourth,
    Ship,
}

fn step(line: &Line, action: &Action) -> Option<Line> {
    let mut next = line.clone();
    match action {
        Action::Arrive if line.first < ROOM => next.first += 1,
        Action::ToSecond if line.first > 0 && line.second < ROOM => {
            next.first -= 1;
            next.second += 1;
        }
        Action::ToThird if line.second > 0 && line.third < ROOM => {
            next.second -= 1;
            next.third += 1;
        }
        Action::ToFourth if line.third > 0 && line.fourth < ROOM => {
            next.third -= 1;
            next.fourth += 1;
        }
        Action::Ship if line.fourth > 0 => next.fourth -= 1,
        _ => return None,
    }
    Some(next)
}

/// The number of states, or the actions that break the rule.
fn check<S: Clone + Eq + Hash, A>(
    start: S,
    actions: &[A],
    step: impl Fn(&S, &A) -> Option<S>,
    rule: impl Fn(&S) -> bool,
    limit: usize,
) -> Result<usize, Vec<usize>> {
    let mut seen = HashSet::new();
    let mut links: Vec<(u32, u32)> = vec![(0, 0)];
    let mut queue = VecDeque::from([(start.clone(), 0u32)]);
    seen.insert(start);

    while let Some((state, at)) = queue.pop_front() {
        if !rule(&state) {
            let (mut way, mut at) = (Vec::new(), at);
            while at > 0 {
                let (from, action) = links[at as usize];
                way.push(action as usize);
                at = from;
            }
            way.reverse();
            return Err(way);
        }

        let mut is_stuck = true;

        for (i, action) in actions.iter().enumerate() {
            let Some(next) = step(&state, action) else { continue };
            is_stuck = false;

            if seen.len() < limit && seen.insert(next.clone()) {
                queue.push_back((next, links.len() as u32));
                links.push((at, i as u32));
            }
        }

        assert!(!is_stuck);
    }

    Ok(seen.len())
}

fn line() {
    let start = Line { first: 0, second: 0, third: 0, fourth: 0 };
    let actions = [Action::Arrive, Action::ToSecond, Action::ToThird, Action::ToFourth, Action::Ship];
    let has_room = |l: &Line| l.first + l.second + l.third + l.fourth <= 4 * ROOM;

    match check(start, &actions, step, has_room, 2_000_000) {
        Ok(states) => println!("{states} states"),
        Err(way) => println!("{:?}", way.iter().map(|i| &actions[*i]).collect::<Vec<_>>()),
    }
}
