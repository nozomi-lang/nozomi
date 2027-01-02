//! Which lazy chains something copies, also in another function: `big orders |> .clone`.
//!
//! Each function says what its chains are made of. After that, each `.clone` is followed to all
//! steps that it copies, and there must be a second one of each.

use super::*;

/// What a lazy chain is made of.
#[derive(Clone, Default)]
pub(super) struct Made {
    /// What in it can't be copied, and where that is.
    pub fixed: Option<(String, Span)>,
    /// The parameters whose steps are in it.
    pub params: Vec<usize>,
    /// The functions that gave it.
    pub calls: Vec<String>,
}

impl Made {
    pub fn fixed(why: impl Into<String>, at: &Span) -> Made {
        Made { fixed: Some((why.into(), at.clone())), ..Made::default() }
    }
    pub fn with(mut self, other: Made) -> Made {
        self.fixed = self.fixed.or(other.fixed);
        self.params.extend(other.params);
        self.calls.extend(other.calls);
        self
    }
}

/// The chains of one function.
#[derive(Default)]
pub(super) struct Chains {
    /// What it gives.
    pub result: Made,
    /// Each `.clone` of one.
    pub copies: Vec<(Made, Span)>,
    /// What it gives to which parameter of another function.
    pub given: Vec<(String, usize, Made, Span)>,
}

/// A chain that has to be copied.
struct Copied<'c> {
    made: &'c Made,
    /// The function that has it, and where it is there.
    by: &'c str,
    at: &'c Span,
    /// The function that gets it, and the `.clone`.
    copier: Option<(&'c str, &'c Span)>,
}

/// What can't be copied in `made`, also if another function made that part.
fn why_fixed<'c>(
    made: &'c Made,
    all: &'c HashMap<String, Chains>,
    seen: &mut HashSet<&'c str>,
) -> Option<&'c (String, Span)> {
    let of_call = |name: &'c String| {
        let is_new = seen.insert(name);
        all.get(name).filter(|_| is_new).and_then(|of| why_fixed(&of.result, all, seen))
    };
    made.fixed.as_ref().or_else(|| made.calls.iter().find_map(of_call))
}

impl Lowerer<'_> {
    pub(super) fn copy_chains(&mut self, p: &mut Program, all: &HashMap<String, Chains>) {
        let chains = || p.fns.iter().filter_map(|f| Some((f.name.as_str(), all.get(&f.name)?)));
        let copies = chains().flat_map(|(by, of)| of.copies.iter().map(move |(made, at)| (made, by, at)));
        let mut work: Vec<_> = copies.map(|(made, by, at)| Copied { made, by, at, copier: None }).collect();
        let mut copied = HashSet::new();

        while let Some(c) = work.pop() {
            if let Some(why) = why_fixed(c.made, all, &mut HashSet::new()) {
                self.no_copy(&c, why);
            }

            let clone = c.copier.map_or(c.at, |copier| copier.1);
            let mut parts = vec![(c.made, c.by)];

            while let Some((made, by)) = parts.pop() {
                for &i in made.params.iter().filter(|&&i| copied.insert((by.to_string(), Some(i)))) {
                    for (from, of) in chains() {
                        let given = of.given.iter().filter(|(to, n, ..)| to == by && *n == i);
                        let copier = Some((by, clone));
                        work.extend(given.map(|(_, _, made, at)| Copied { made, by: from, at, copier }));
                    }
                }

                let new = made.calls.iter().filter(|name| copied.insert((name.to_string(), None)));
                parts.extend(new.filter_map(|name| Some((&all.get(name)?.result, name.as_str()))));
            }
        }

        p.copied_chains = copied;
    }

    /// The Rust type of a chain has each step in it. If a function gives itself a chain with one step
    /// more, there is no end to that.
    pub(super) fn check_endless_chains(&mut self, p: &mut Program) {
        let is_chain = |t: &Ty| matches!(t, Ty::Lazy(_));
        let mut calls: HashMap<String, Vec<String>> = HashMap::new();

        for f in p.fns.iter_mut().filter(|f| is_chain(&f.ret) || f.params.iter().any(|p| is_chain(&p.1))) {
            let mut names = Vec::new();
            called(&mut f.body, &mut names);
            calls.insert(f.name.clone(), names);
        }

        for f in p.fns.iter() {
            let Some(first) = calls.get(&f.name) else { continue };
            let (mut work, mut seen) = (first.iter().collect::<Vec<_>>(), HashSet::new());

            while let Some(name) = work.pop() {
                work.extend(calls.get(name).filter(|_| seen.insert(name)).into_iter().flatten());
            }

            if seen.contains(&f.name) {
                let name = function_name(&f.name).unwrap_or(&f.name);
                let how = if f.params.iter().any(|p| is_chain(&p.1)) { "take" } else { "give" };
                let message = format!("`{name}` calls itself, so it can't {how} a lazy chain");
                self.error("unsupported", &f.span, message).help =
                    Some("make a Vector of the items with `.collect`".into());
            }
        }
    }

    fn no_copy(&mut self, c: &Copied, (why, there): &(String, Span)) {
        if self.notes.errors.iter().any(|e| e.span == *c.at) {
            return;
        }

        let message = match c.copier.and_then(|copier| function_name(copier.0)) {
            Some(name) => format!("`{name}` needs a lazy chain that can be copied"),
            None => "this lazy chain can't be copied".into(),
        };
        let e = self.error("missing-impl", c.at, message);
        e.notes.push((there.clone(), why.clone()));
        e.notes.extend(c.copier.map(|copier| (copier.1.clone(), "it is copied here".into())));
        e.help = Some("write the chain a second time, or make a Vector of its items with `.collect`".into());
    }
}

/// The functions that `e` calls.
fn called(e: &mut Expr, names: &mut Vec<String>) {
    if let Kind::Call(name, _) = &e.kind {
        names.push(name.clone());
    }

    e.parts(&mut |x| called(x, names));
}
