//! What was known at each check that stays, for `nozomi why`.

use super::*;
use crate::ast::Span;

/// The notes of one function. A check that went later still has one.
#[derive(Debug, Clone, Default)]
pub struct Notes {
    /// The two numbers of a `+`, `-` or `*`, by where that is.
    pub numbers: HashMap<Span, [Number; 2]>,
    /// Each `a - b` that a test for `a >= b` before it would prove.
    pub comparable: HashSet<Span>,
    /// The indices, by where they are.
    pub indices: HashMap<Span, Index>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Number {
    /// `None`: nobody follows numbers of this type.
    pub range: Option<Range>,
    /// It changes through a `&mut` or in a closure, so it can be anything.
    pub is_shared: bool,
}

/// Why nothing shows that an index is inside its list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Index {
    /// It would if the program had tested `index < list.len`.
    Untested,
    /// Nobody knows how long this list is: it isn't a variable or a field of one.
    UnknownList,
    /// A raw pointer leads to the list.
    Address,
    UnknownIndex,
}

impl Prover<'_> {
    pub(super) fn note_numbers(&mut self, op: BinOp, at: &Span, numbers: [(&Expr, Option<Range>); 2], st: &State) {
        if self.notes.is_none() {
            return;
        }

        let [(a, _), (b, y)] = numbers;
        let mut tested = st.clone();
        self.learn_rooms(b, a, 0, &mut tested);
        let is_larger = self.known(a, &tested).zip(y).is_some_and(|(x, y)| x.0 >= y.1);
        let is_comparable = op == BinOp::Sub && (is_larger || self.difference(a, b, &tested).is_some());
        let Some(notes) = &mut self.notes else { return };
        let shared = &self.names.shared;
        let is_shared = |e: &Expr| lengths::path(e).is_some_and(|p| shared.contains(p.split('.').next().unwrap_or("")));
        let numbers = numbers.map(|(e, range)| Number { range, is_shared: is_shared(e) });
        notes.numbers.insert(at.clone(), numbers);

        if is_comparable {
            notes.comparable.insert(at.clone());
        }
    }

    pub(super) fn note_index(&mut self, list: &Expr, index: &Expr, st: &State) {
        if self.notes.is_none() {
            return;
        }

        let why = match lengths::path(list) {
            None if lengths::written(list).is_some_and(|n| self.would_fit(index, (0, n - 1), list, st)) => {
                Index::Untested
            }
            None if lengths::written(list).is_some() => Index::UnknownIndex,
            None => Index::UnknownList,
            Some(path) if self.names.has_address(&path) => Index::Address,
            Some(path) => {
                let mut tested = st.clone();
                self.fit(index, vec![(path.into(), 1)], &mut tested);
                if self.fits_in(list, index, None, &tested) {
                    Index::Untested
                } else {
                    Index::UnknownIndex
                }
            }
        };

        if let Some(notes) = &mut self.notes {
            notes.indices.insert(index.span.clone(), why);
        }
    }

    /// Would the index be inside, if the program had tested that it is in this range?
    fn would_fit(&self, index: &Expr, range: Range, list: &Expr, st: &State) -> bool {
        let mut tested = st.clone();
        self.limit(index, range, &mut tested);
        self.fits_in(list, index, None, &tested)
    }
}
