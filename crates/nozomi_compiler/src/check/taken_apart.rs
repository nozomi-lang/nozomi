//! Patterns for what is in a value, where the value itself needs a `try`, an `await` or its
//! arguments first.

use super::patterns::of_library;
use super::*;
use crate::fix::Fix;

impl Checker<'_> {
    /// The type that `pats` are for. If that is what is in the `t` of `value`, the value has the
    /// mistake, and not each of its patterns.
    pub(super) fn taken_apart(&mut self, value: &Expr, t: Ty, pats: &[&Pat]) -> Ty {
        let pats: Vec<&Pat> = pats.iter().flat_map(|p| cases(p)).collect();
        let whole = self.resolve(&t);
        let (mut inside, mut words, mut help) = (whole.clone(), Vec::new(), None);

        if pats.is_empty() {
            return t;
        }

        while !pats.iter().all(|p| self.may_match(p, &inside)) {
            if pats.iter().any(|p| self.may_match(p, &inside)) {
                return t;
            }

            let Some((next, word, why)) = self.step_inside(&inside, &value.span) else { return t };
            inside = self.resolve(&next);
            words.insert(0, word);
            help = help.or(Some(why));
        }

        let Some(help) = help else { return t };
        let (wanted, found) = (self.show(&inside), self.show(&whole));
        let is_twice = words.len() > 1;
        let word = words.into_iter().collect::<Option<Vec<_>>>().map(|all| all.join(" "));
        let help = word.as_ref().filter(|_| is_twice).map_or(help, |word| format!("write `{word}` before it"));
        let e = self.error("type-mismatch", &value.span, format!("expected `{wanted}`, found `{found}`"));
        e.label = Some(format!("the patterns here are for a `{wanted}`"));
        e.help = Some(help);
        e.fix = word.and_then(|word| Fix::inside(&value.span, &word));
        inside
    }

    /// What is in this value, the word that takes it out, if one does that here, and a help.
    pub(super) fn step_inside(&mut self, t: &Ty, span: &Span) -> Option<(Ty, Option<&'static str>, String)> {
        match t {
            Ty::Fn(params, ret) if params.iter().any(|p| !p.optional) => {
                Some(((**ret).clone(), None, self.uncalled(t)?))
            }
            Ty::Con(n, args) if n == "Option" || n == "Result" => {
                let (help, can_try) = self.taken_out(t)?;
                Some((args[0].clone(), can_try.then_some("try"), help))
            }
            _ if self.is_future(t) || self.becomes_future(t) => {
                let made = if self.is_future(t) { t.clone() } else { self.member(t, INTO_FUTURE, span) };
                let Ty::Con(_, args) = self.resolve(&made) else { return None };
                let awaits = self.ret.last().map_or(Awaits::No, |r| r.awaits);
                let can_await = matches!(awaits, Awaits::Yes | Awaits::AtTop);
                Some((args.first()?.clone(), can_await.then_some("await"), "`await` it first".into()))
            }
            _ => None,
        }
    }

    /// `false` if this pattern surely isn't for a value of this type.
    fn may_match(&self, p: &Pat, t: &Ty) -> bool {
        let t = self.resolve(t);

        match (&p.kind, &t) {
            (_, Ty::Var(_) | Ty::Error) => true,
            (PatKind::Tuple(items), Ty::Tuple(ts)) => items.len() == ts.len(),
            (PatKind::Tuple(_) | PatKind::Slice { .. }, Ty::Con(n, _)) => {
                matches!(p.kind, PatKind::Slice { .. }) && !is_around(n) && !self.becomes_future(&t)
            }
            (PatKind::Variant { name, .. }, Ty::Con(n, _)) => {
                // Also with the type before it, as in `Option.None`.
                match n.as_str() {
                    "Result" => matches!(name.as_str(), "Ok" | "Err"),
                    "Option" => matches!(name.as_str(), "Some" | "None"),
                    // The `Either` of a crate can be a future too.
                    _ if self.enum_with_variant(name, &t).is_some() => true,
                    _ if of_library(name).is_some() => false,
                    _ => n != ASYNC && !self.becomes_future(&t),
                }
            }
            (PatKind::Lit(_) | PatKind::Range { .. } | PatKind::Struct { .. }, Ty::Con(n, _)) => {
                !is_around(n) && !self.becomes_future(&t)
            }
            (_, Ty::Con(..)) => true,
            _ => false,
        }
    }
}

fn is_around(name: &str) -> bool {
    matches!(name, "Option" | "Result") || name == ASYNC
}

/// The patterns in this one that say what they are for.
fn cases(p: &Pat) -> Vec<&Pat> {
    match &p.kind {
        PatKind::Wild | PatKind::Bind { .. } => vec![],
        PatKind::Or(all) => all.iter().flat_map(cases).collect(),
        PatKind::As(inner, _) => cases(inner),
        _ => vec![p],
    }
}
