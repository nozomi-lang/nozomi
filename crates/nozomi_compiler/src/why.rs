//! `nozomi why`: what a function does that takes time and isn't seen in its code.
//!
//! All of it is read from the program that the build prints as Rust, after `ranges.rs`. So this
//! is what Nozomi leaves to `rustc`, which may still remove some of it.

mod allocations;
mod checks;
mod reuse;

use crate::ast::Span;
use crate::build::{with_notes, BuildError, Translated};
use crate::constants::LENT;
use crate::core::{self, Expr, Iter, Kind, Program, Stmt};
use crate::link::Sources;
use crate::rust::without_parens;
use nozomi_syntax::table::{HashSet, New};

pub struct Why {
    /// The functions of the program, without the library's, in the order of their files.
    pub functions: Vec<Function>,
    pub sources: Sources,
    pub program: Program,
}

pub struct Function {
    /// `parse` or `Order.total`
    pub name: String,
    pub at: Span,
    /// In the order of the file.
    pub found: Vec<Found>,
    /// For `missed_boxes`: how many new values get the box of an old one.
    pub reused: usize,
}

pub struct Found {
    /// For a check: `+`, `[]` for an index, `[..]` for a part, or the name of a method.
    pub sign: &'static str,
    /// The place that an error would have.
    pub at: Span,
    pub in_loop: bool,
    /// ``overflow in `left - 1` ``
    pub what: String,
    /// Why it is there, and what removes it.
    pub why: String,
}

/// The overflow and index checks that stay in the program that this file belongs to.
pub fn checks(path: &str, source: &str) -> Result<Why, BuildError> {
    let mut t = with_notes(path, source)?;
    let notes = t.program.notes.take().unwrap_or_default();
    Ok(in_functions(t, |f, sources, program| checks::find(f, notes.get(&f.name), sources, program)))
}

/// What the functions of that program get memory for.
pub fn allocations(path: &str, source: &str) -> Result<Why, BuildError> {
    let t = with_notes(path, source)?;
    let all = allocations::Allocating::of(&t.program);
    Ok(in_functions(t, |f, sources, program| allocations::find(f, &all, sources, program)))
}

/// The new values in them that need a new box, though a `match` has opened one that they fit into.
pub fn missed_boxes(path: &str, source: &str) -> Result<Why, BuildError> {
    let t = with_notes(path, source)?;
    let mut why = in_functions(t, reuse::find);

    for f in &mut why.functions {
        // A generic function is there once for each type that it is used with.
        let same = why.program.fns.iter().filter(|g| g.span == f.at && g.written.as_ref() == Some(&f.name));
        f.reused = same.map(|g| reuse::count(g, &why.program)).max().unwrap_or(0);
    }

    Ok(why)
}

fn in_functions(t: Translated, find: impl Fn(&core::Function, &Sources, &Program) -> Vec<Found>) -> Why {
    let Translated { program, sources, file, .. } = t;
    let is_library = |at: &Span| file.library.iter().any(|l| l.contains(&at.start));
    let mut functions: Vec<Function> = Vec::new();

    for f in program.fns.iter().filter(|f| !is_library(&f.span)) {
        let Some(name) = &f.written else { continue };
        let mut found = find(f, &sources, &program);
        found.retain(|c| !is_library(&c.at));

        // A generic function is there once for each type that it is used with.
        match functions.iter_mut().find(|g| g.at == f.span && g.name == *name) {
            Some(same) => same.found.append(&mut found),
            None => functions.push(Function { name: name.clone(), at: f.span.clone(), found, reused: 0 }),
        }
    }

    for f in &mut functions {
        let mut seen = HashSet::new();
        f.found.retain(|c| seen.insert((c.sign, c.at.clone())));
        f.found.sort_by_key(|c| (c.at.start, c.at.end));
    }

    functions.sort_by_key(|f| f.at.start);
    Why { functions, sources, program }
}

/// A part of a function.
enum Node<'a> {
    Expr(&'a Expr),
    Stmt(&'a Stmt),
}

/// Goes through all of `e`, and tells `see` whether a part is in a loop.
fn walk(e: &mut Expr, in_loop: bool, see: &mut dyn FnMut(Node, bool)) {
    see(Node::Expr(e), in_loop);

    match &mut e.kind {
        Kind::Block(stmts, last) => {
            for s in stmts {
                see(Node::Stmt(s), in_loop);

                match s {
                    Stmt::Let { value, else_, .. } => {
                        walk(value, in_loop, see);
                        else_.iter_mut().for_each(|x| walk(x, in_loop, see));
                    }
                    Stmt::Assign(place, value) | Stmt::Update(place, _, value, ..) => {
                        walk(value, in_loop, see);
                        walk(place, in_loop, see);
                    }
                    Stmt::For { iter, body, .. } => {
                        match iter {
                            Iter::Range(a, b, _) => {
                                walk(a, in_loop, see);
                                walk(b, in_loop, see);
                            }
                            Iter::Items(x) | Iter::User(x, _) | Iter::Rust(x, _) => walk(x, in_loop, see),
                        }

                        walk(body, true, see);
                    }
                    Stmt::While(test, body) => {
                        walk(test, true, see);
                        walk(body, true, see);
                    }
                    Stmt::Expr(x) => walk(x, in_loop, see),
                }
            }

            last.iter_mut().for_each(|x| walk(x, in_loop, see));
        }
        // It may be called for each item of a list.
        Kind::Closure { body, .. } => walk(body, true, see),
        // It is in the program itself, and nothing is left to do.
        Kind::Std(LENT, _) => {}
        // The list is only there for the ownership check.
        Kind::Std("index.first", xs) => walk(&mut xs[1], in_loop, see),
        _ => e.parts(&mut |x| walk(x, in_loop, see)),
    }
}

/// The code at a place on one line, and not too much of it.
fn text(sources: &Sources, at: &Span) -> String {
    const LONGEST: usize = 60;
    let text: Vec<&str> = sources.text(at).split_whitespace().collect();
    let text = text.join(" ");
    let text = without_parens(&text);

    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}
