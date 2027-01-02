//! Warnings: code that is allowed, but probably not what was meant.
//!
//! `walk.rs` finds what the program's text shows. The type checker, `lower/`,
//! `ownership/` and `link.rs` add what only they know, and `settle` puts it
//! all together.

mod slashes;
mod walk;

pub(crate) use slashes::find as short_comments;
pub(crate) use walk::{leaves, span_of, walk};

use crate::ast::{File, Span, Type};
use crate::check::CheckError;
use crate::fix::{Applies, Fix};
use crate::link::Sources;
use nozomi_syntax::table::{HashMap, HashSet};
use nozomi_syntax::templates::spec_of_braces;

/// These fire on good code too, so only `nozomi lint --pedantic` shows them.
pub const PEDANTIC: &[&str] = &["wildcard-match"];

#[derive(Default)]
pub struct Found {
    pub warnings: Vec<CheckError>,
    /// The names that change and that nothing reads. For a `&mut`, a change is a use.
    pub unread: Vec<CheckError>,
    /// Texts with a name between braces that could be a hole: the text, and what is in the braces.
    pub braces: Vec<(Span, String)>,
    /// Each attribute, and the statement it is about.
    pub attributes: Vec<(Span, Span)>,
    /// Loops that go on when their task has to stop.
    pub endless: Vec<Endless>,
}

/// `while true`, where `_ = await Time.sleep every` throws away that the task has to stop.
pub struct Endless {
    /// The `true`.
    cond: Span,
    statement: Span,
    /// `await Time.sleep every`
    waits: Span,
    place: Place,
    /// The function can give `()`, so the loop can end.
    can_edit: bool,
}

/// Where the statement is in its loop. An edit changes nothing else only if that is clear.
#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    First,
    Last,
    Between,
    /// Not a line of the loop itself, but of a block in it.
    Deeper,
}

/// The warnings to show, in order, without those that the program expects
/// with `#[expect(unused-variable)]`. `borrows` has the names that stand for a borrow.
pub(crate) fn settle(found: Found, borrows: &HashMap<usize, Type>, file: &File, sources: &Sources) -> Vec<CheckError> {
    let Found { mut warnings, unread, braces, attributes, endless } = found;
    warnings.extend(braces.into_iter().flat_map(|(text, name)| plain_braces(&text, &name, sources)));
    warnings.extend(endless.iter().map(|found| endless_loop(found, sources)));
    let is_mut = |w: &CheckError| matches!(borrows.get(&w.span.start), Some(Type::Ref { mutable: true, .. }));
    warnings.extend(unread.into_iter().filter(|w| !is_mut(w)));
    let is_own = |span: &Span| !file.library.iter().chain(&file.other_packages).any(|l| l.contains(&span.start));
    let mut expected = Vec::new();

    for (span, over) in attributes {
        let text = sources.text(&span).trim();
        let Some(names) = text.strip_prefix("#[expect(").and_then(|t| t.strip_suffix(")]")) else { continue };
        expected.extend(names.split(',').map(|n| (n.trim(), span.clone(), over.clone(), false)));
    }

    warnings.retain(|w| {
        let own = expected.iter_mut().find(|(name, _, over, _)| *name == w.code && over.contains(&w.span.start));
        let is_expected = own.map(|e| e.3 = true).is_some();
        !is_expected && is_own(&w.span)
    });

    for (name, span, _, _) in expected.iter().filter(|e| !e.3 && !PEDANTIC.contains(&e.0) && is_own(&e.1)) {
        let mut w = CheckError::new("unmet-expect", span, format!("there is no `{name}` here to expect"));
        w.help = Some("remove this line".into());
        warnings.push(w);
    }

    // The first one says more, if two are about the same place.
    let unused = warnings.iter().filter(|w| w.code == "unused-variable");
    let unused: HashSet<Span> = unused.map(|w| w.span.clone()).collect();
    warnings.retain(|w| w.code != "unused-mut" || !unused.contains(&w.span));
    // Nobody reads a `()`, so that isn't the mistake.
    let nothing: Vec<Span> = warnings.iter().filter(|w| w.code == "named-nothing").map(|w| w.span.clone()).collect();
    warnings.retain(|w| w.code != "unused-variable" || !nothing.contains(&w.span));
    warnings.sort_by_key(|w| (w.span.start, w.span.end));
    // A generic function is lowered once for each type. Two crates on one line are two problems.
    warnings.dedup_by(|a, b| a.span == b.span && a.code == b.code && a.code != "rust-crate");

    for w in &mut warnings {
        w.fix = w.fix.take().map(|f| f.keep_parens(|span| sources.text(span).to_string()));
    }

    crate::fix::leave_out_broken(&mut warnings, sources);
    warnings
}

fn endless_loop(found: &Endless, sources: &Sources) -> CheckError {
    let Endless { cond, statement, waits, place, .. } = found;
    let waits = sources.text(waits);
    let message = "this loop never ends: once its task has to stop, this `await` gives an `Err` at once, each time";
    let mut w = CheckError::new("endless-loop", statement, message);
    let in_cond = format!("({waits}).is_ok");

    w.help = Some(match place {
        _ if waits.contains('\n') => "end the loop when it does".into(),
        Place::Deeper => "end the loop when it does".into(),
        Place::First => format!("end the loop with it: `while {in_cond}`"),
        Place::Last | Place::Between => format!("end the loop with it: `break if ({waits}).is_err`"),
    });

    // The line has nothing else on it, and the loop starts on another one.
    let text = sources.whole();
    let line = text[..statement.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[statement.end..].find('\n').map_or(text.len(), |i| statement.end + i + 1);
    let is_alone = cond.end < line && text[line..end].trim() == sources.text(statement);

    w.fix = match place {
        _ if !found.can_edit || !is_alone || waits.contains('\n') => None,
        Place::First => Fix::replace(Applies::Machine, cond.clone(), in_cond).map(|mut fix| {
            fix.edits.extend(Fix::replace(Applies::Machine, line..end, "").into_iter().flat_map(|f| f.edits));
            fix
        }),
        Place::Last => Fix::replace(Applies::Machine, statement.clone(), format!("break if ({waits}).is_err")),
        Place::Between | Place::Deeper => None,
    };
    w
}

/// A warning for each `{name}` in this text that isn't `#{name}`.
fn plain_braces(text: &Span, inside: &str, sources: &Sources) -> Vec<CheckError> {
    let (written, braces) = (sources.text(text), format!("{{{inside}}}"));

    // `r"…"` has no holes.
    if written.starts_with('r') {
        return Vec::new();
    }

    let name = inside.split(':').next().unwrap_or(inside);
    let places = written.match_indices(&braces).filter(|(at, _)| !written[..*at].ends_with('#'));

    places
        .map(|(at, _)| {
            let start = text.start + at;
            let message = format!("this text has `{braces}` in it, and not the value of `{name}`");
            let mut w = CheckError::new("plain-braces", &(start..start + braces.len()), message);
            let hole = match inside.split_once(':').map(|(value, spec)| (value, spec_of_braces(spec))) {
                // `.2f` of Python is `.2` here.
                Some((value, Some(spec))) => format!("#{{{value}:{spec}}}"),
                _ => format!("#{braces}"),
            };
            w.help = Some(format!("write `{hole}`"));
            w.fix = match hole.ends_with(&braces) {
                true => Fix::insert(Applies::Maybe, start, "#"),
                false => Fix::replace(Applies::Maybe, start..start + braces.len(), hole),
            };
            w
        })
        .collect()
}
