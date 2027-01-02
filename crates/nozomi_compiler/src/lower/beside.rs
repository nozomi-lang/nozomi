//! A program with a wrong type somewhere still has functions that are right, and the mistakes with
//! borrows in those are mistakes however the wrong one is repaired. So the wrong ones get no body,
//! and neither does a function that needs to know more of them than their written types say.

use super::*;
use crate::check::names::{bound_by, refs_fn};

/// What is known about a program beside its wrong types.
#[derive(Debug, Default)]
pub struct Beside {
    /// The functions that are left out.
    pub left_out: Vec<Span>,
    /// The functions that one of those mentions, with the parameters that have no type. A call can
    /// give them a `&mut`, or a value with borrows in it, and nobody knows that now.
    pub open: Vec<(Span, Vec<String>)>,
}

impl Beside {
    /// The functions that not everything is known of.
    pub fn functions(&self) -> Vec<Span> {
        self.left_out.iter().chain(self.open.iter().map(|(part, _)| part)).cloned().collect()
    }

    /// Is this true however the wrong types are repaired?
    pub fn is_sure(&self, e: &CheckError) -> bool {
        let is_in = |part: &Span| part.contains(&e.span.start);
        let names = |name: &String| e.message.contains(&format!("`{name}`"));
        let can_change = |open: &[String]| e.code == "type-mismatch" || open.iter().any(names);
        e.code != "unsupported"
            && !self.left_out.iter().any(is_in)
            && !self.open.iter().any(|(part, open)| is_in(part) && can_change(open))
    }
}

impl<'a> Typed<'a> {
    fn own_functions(&self, library: &[Span]) -> Vec<(&'a FnDef, bool)> {
        let methods = self.methods.values().flatten().map(|m| m.0).chain(self.defaults.values().flatten().copied());
        let all = self.free_fns.values().map(|f| (*f, false)).chain(methods.map(|f| (f, true)));
        all.filter(|(f, _)| !library.iter().any(|part| part.contains(&f.span.start))).collect()
    }

    /// Leaves out the functions with these errors. `false` if an error is in none of them: then
    /// nobody knows what it is about.
    pub(crate) fn leave_out(&mut self, errors: &[CheckError], library: &[Span]) -> bool {
        let all = self.own_functions(library);

        errors.iter().all(|e| {
            // What is missing at the end of a body is an error right after it.
            let is_in = |part: Span| (part.start..=part.end).contains(&e.span.start);
            let around = all.iter().map(|f| f.0).filter(|f| is_in(whole(f)));
            // A script has functions between the lines of its `main`.
            let Some(def) = around.min_by_key(|f| whole(f).len()) else { return false };
            *self.left_out.entry(def as *const _).or_insert(true) &= is_in(def.body.span.clone());
            true
        })
    }
}

fn whole(def: &FnDef) -> Span {
    def.span.start..def.body.span.end
}

impl<'a> Lowerer<'a> {
    pub(super) fn beside(&self) -> Beside {
        let all = self.t.own_functions(self.library);
        let (left_out, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(def, _)| self.is_left_out(def));
        let (mut names, mut members) = (Vec::new(), Vec::new());
        left_out.iter().for_each(|(def, _)| refs_fn(def, &mut names, &mut members));
        let mut open = Vec::new();

        for (def, is_method) in rest {
            let mentioned = if is_method { &members } else { &names };

            if mentioned.contains(&def.name) && !self.t.promised.contains_key(&(def as *const _)) {
                let mut params = Vec::new();
                def.params.iter().filter(|p| p.ty.is_none()).for_each(|p| bound_by(&p.pat, &mut params));
                open.push((whole(def), params));
            }
        }

        Beside { left_out: left_out.into_iter().map(|(def, _)| whole(def)).collect(), open }
    }

    pub(super) fn is_left_out(&self, def: &FnDef) -> bool {
        self.t.left_out.contains_key(&(def as *const _))
    }

    /// Leaves out the functions of this round that read something wrong, and those that ask one of
    /// them for more than its types say. `false` if there are none.
    pub(super) fn leave_out_more(&mut self, all: &[Lowered<'a>]) -> bool {
        if self.t.left_out.is_empty() {
            return false;
        }

        let mut unsaid: HashSet<*const FnDef> = HashSet::new();
        let (left_out, mut rest): (Vec<_>, Vec<_>) = all.iter().partition(|f| self.is_left_out(f.job.def));
        unsaid.extend(left_out.iter().filter(|f| !self.says_all(&f.job)).map(|f| f.job.def as *const _));
        let before = self.t.left_out.len();

        loop {
            let needs_more = |f: &&Lowered| f.notes.asked.iter().any(|(asked, _)| unsaid.contains(&asked.key.0));
            let (wrong, right): (Vec<&Lowered>, Vec<_>) =
                rest.into_iter().partition(|f| f.notes.is_wrong || needs_more(f));

            if wrong.is_empty() {
                break;
            }

            for f in wrong {
                self.t.left_out.entry(f.job.def).or_insert(true);

                if !self.says_all(&f.job) {
                    unsaid.insert(f.job.def);
                }
            }

            rest = right;
        }

        self.t.left_out.len() > before
    }

    /// Do the types of this function say all that its callers have to know?
    fn says_all(&mut self, job: &Job<'a>) -> bool {
        let def = job.def;
        let is_promised = self.t.promised.contains_key(&(def as *const _));
        let gives = is_promised || def.ret.is_some() || job.ret == Ty::Unit;
        let is_written = gives && (is_promised || def.params.iter().all(|p| p.ty.is_some()));
        let is_known = is_written
            && self.t.left_out.get(&(def as *const _)) != Some(&false)
            && !has_error(&self.t.fns[&(def as *const _)])
            && job.local.is_none()
            && !def.is_async;
        let mut all = job.params.iter().map(Ty::strip).chain([&job.ret]);
        is_known && all.all(|t| !matches!(t, Ty::Fn(..)) && !self.holds(t))
    }

    /// Nothing that the rounds before have found may stay, since it can come from a function that is
    /// left out now.
    pub(super) fn start_over(&mut self) {
        self.modes.clear();
        self.needed.clear();
        self.given_mut.clear();
        self.guessed.clear();
        self.funs = Default::default();
        self.changing_stored.clear();
        self.storing_futures.clear();
        self.copied_windows.clear();
        self.refusing.clear();
        self.refused.clear();
        self.if_others.clear();
        self.dyns.clear();
        self.last.clear();
    }
}

/// Was something in this type wrong?
pub(super) fn has_error(t: &check::Ty) -> bool {
    match t {
        check::Ty::Error => true,
        check::Ty::Var(_) | check::Ty::Param(_) => false,
        check::Ty::Con(_, ts) | check::Ty::Tuple(ts) => ts.iter().any(has_error),
        check::Ty::Fn(ps, r) => ps.iter().any(|p| has_error(&p.ty)) || has_error(r),
    }
}
