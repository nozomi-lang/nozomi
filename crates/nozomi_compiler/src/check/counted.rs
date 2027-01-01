//! A call with too few or too many arguments: which one is missing, and which one doesn't belong.

use super::{Checker, Ty};
use crate::ast::Span;
use crate::fix::{Applies, Fix};

/// More would be too many ways to look at, and nobody writes them.
const MOST: usize = 10;

impl Checker<'_> {
    /// The help for a call that `takes` these and is `given` those.
    pub(super) fn miscounted(&self, takes: &[Ty], given: &[(Ty, Span)], call: &Span) -> (Option<String>, Option<Fix>) {
        let types: Vec<Ty> = given.iter().map(|g| g.0.clone()).collect();
        let help = match given.len() < takes.len() {
            true => self.missing_ones(takes, &types),
            false => match self.apart_from_its_function(takes, given, call).or_else(|| self.extra_one(takes, given)) {
                Some((help, fix)) => return (Some(help), fix),
                None => self.listed(takes).map(|all| format!("it takes only {all}")),
            },
        };
        let usual = || "there is no currying: a call passes every argument that has no default".into();
        (Some(help.unwrap_or_else(usual)), None)
    }

    /// The help for a function where its result was meant.
    pub(super) fn uncalled(&self, t: &Ty) -> Option<String> {
        let Ty::Fn(params, _) = self.resolve(t) else { return None };
        let takes: Vec<Ty> = params.into_iter().filter(|p| !p.optional).map(|p| p.ty).collect();
        let types = self.listed(&takes).unwrap_or_else(|| "its arguments".into());
        Some(format!("nothing calls this function: it needs {types}"))
    }

    fn missing_ones(&self, takes: &[Ty], given: &[Ty]) -> Option<String> {
        let ways = self.left_out(takes, given);
        let of = |way: &Vec<usize>| way.iter().map(|i| takes[*i].clone()).collect::<Vec<_>>();
        let Some(first) = ways.first() else { return self.listed(takes).map(|all| format!("it takes {all}")) };
        let types = self.listed(&of(first));

        // Without its last arguments, a call looks as in a language where that gives a function.
        let looks_curried = ways.contains(&(given.len()..takes.len()).collect());
        let why = if looks_curried { ", and there is no currying" } else { "" };

        if let ([_], [i]) = (&ways[..], &first[..]) {
            let a = types.map(|a| format!(", {a}")).unwrap_or_default();
            return Some(format!("the {} argument is missing{a}{why}", ordinal(*i)?));
        }

        if ways.iter().all(|way| self.listed(&of(way)) == types) {
            let are = if first.len() == 1 { "is" } else { "are" };
            return types.map(|types| format!("{types} {are} missing{why}"));
        }

        self.listed(takes).map(|all| format!("it takes {all}{why}"))
    }

    /// `area half 3.0 2.0`, where `half 3.0` is one argument.
    fn apart_from_its_function(
        &self,
        takes: &[Ty],
        given: &[(Ty, Span)],
        call: &Span,
    ) -> Option<(String, Option<Fix>)> {
        let mut found = (0..given.len()).filter_map(|i| {
            let Ty::Fn(params, result) = self.resolve(&given[i].0) else { return None };
            let params: Vec<_> = params.iter().filter(|p| !p.optional).collect();
            let end = i + params.len();
            let is_right = end < given.len()
                && given.len() - params.len() == takes.len()
                && params.iter().zip(&given[i + 1..]).all(|(p, g)| p.label.is_none() && self.could_be(&p.ty, &g.0));
            let types: Vec<Ty> = given.iter().map(|g| g.0.clone()).collect();
            let grouped = [&types[..i], &[*result], types.get(end + 1..)?].concat();
            let fits = is_right && takes.iter().zip(&grouped).all(|(p, g)| self.could_be(p, g));
            fits.then(|| given[i].1.start..given[end].1.end)
        });

        let group = found.next().filter(|_| found.next().is_none())?;
        let is_in_order = call.start <= group.start && group.start < group.end && group.end <= call.end;
        let help = "put parentheses around the call that gives one of them: `f (g x)`";
        Some((help.into(), is_in_order.then(|| Fix::around(Applies::Maybe, group)).flatten()))
    }

    /// The only one without which the others fit.
    fn extra_one(&self, takes: &[Ty], given: &[(Ty, Span)]) -> Option<(String, Option<Fix>)> {
        let types: Vec<Ty> = given.iter().map(|g| g.0.clone()).collect();
        let ways = self.left_out(&types, takes);
        let ([way], true) = (&ways[..], given.len() == takes.len() + 1) else { return None };
        let i = way[0];
        let at = &given[i].1;
        let is_in_order = given.windows(2).all(|two| two[0].1.end <= two[1].1.start);
        let place = match i.checked_sub(1) {
            Some(before) => Some(given[before].1.end..at.end),
            None => given.get(1).map(|next| at.start..next.1.start),
        };
        let fix = place.filter(|_| is_in_order).and_then(|place| Fix::replace(Applies::Maybe, place, ""));
        Some((format!("the {} argument is one too many", ordinal(i)?), fix))
    }

    /// Each choice of the `more` types without which the others fit the `fewer`. Those that fit
    /// more than a type that can be anything are better.
    fn left_out(&self, more: &[Ty], fewer: &[Ty]) -> Vec<Vec<usize>> {
        if more.len() > MOST {
            return Vec::new();
        }

        // Of a number, only its size can be open.
        let is_open = |t: &Ty| matches!(self.resolve(t), Ty::Var(v) if self.vars[v as usize].kind == super::Kind::Any);
        let mut ways: Vec<(usize, Vec<usize>)> = vec![(0, Vec::new())];

        for (i, t) in more.iter().enumerate() {
            let mut next = Vec::new();

            for (known, out) in ways {
                let place = i - out.len();

                if let Some(other) = fewer.get(place).filter(|other| self.could_be(t, other)) {
                    next.push((known + usize::from(!is_open(t) && !is_open(other)), out.clone()));
                }

                if out.len() < more.len() - fewer.len() {
                    next.push((known, [out, vec![i]].concat()));
                }
            }

            ways = next;
        }

        let best = ways.iter().map(|way| way.0).max();
        ways.into_iter().filter(|way| Some(way.0) == best).map(|way| way.1).collect()
    }

    /// "a `String`, a `u32` and a `f64`", if each of them is known.
    fn listed(&self, types: &[Ty]) -> Option<String> {
        if types.is_empty() || types.iter().any(|t| self.has_open(t)) {
            return None;
        }

        let all: Vec<String> = types.iter().map(|t| format!("a `{}`", self.show(t))).collect();
        let (last, before) = all.split_last()?;
        Some(if before.is_empty() { last.clone() } else { format!("{} and {last}", before.join(", ")) })
    }
}

fn ordinal(i: usize) -> Option<&'static str> {
    let all = ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"];
    all.get(i).copied()
}
