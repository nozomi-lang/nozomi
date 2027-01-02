//! `use std::fs;` and `import { x } from "y"`: what other files and libraries are named with in
//! other languages.

use super::tokens::{Tok, K};
use super::{is_layout, PResult, Parser};
use crate::ast::*;
use crate::lexer::Punct;

/// The help for an `import`.
pub const IMPORT_HELP: &str = "`Fs`, `Json`, `Random` and most of the library need no such line. For your own file \
                               `name.nz`, write `mod Name`";

const DOTS: &str = "a path has a `.` between its parts";

/// What Nozomi has of Rust's library, and whether it needs a `use`.
const OWN: &[(&str, &str, bool)] = &[
    ("BTreeMap", "SortedMap", true),
    ("BinaryHeap", "Heap", true),
    ("Debug", "Debug", false),
    ("Display", "Display", false),
    ("Duration", "Duration", false),
    ("Error", "Error", false),
    ("HashMap", "Map", false),
    ("HashSet", "Set", false),
    ("Mutex", "Mutex", false),
    ("Path", "Path", false),
    ("VecDeque", "Deque", true),
    ("collections", "Map", false),
    ("env", "Env", false),
    ("fs", "Fs", false),
    ("process", "Process", false),
];

/// `SortedMap` for a `BTreeMap`.
pub fn own_of_rust(name: &str) -> Option<&'static str> {
    OWN.iter().find(|own| own.0 == name && own.1 != name).map(|own| own.1)
}

/// Packages of Go for what the language or its library does here, without a `use`.
const STANDARD_OF_GO: &[&str] = &["errors", "fmt", "math", "math/rand", "os", "sort", "strconv", "strings", "time"];

pub const STANDARD_OF_PYTHON: &[&str] = &[
    "collections",
    "functools",
    "io",
    "itertools",
    "json",
    "math",
    "os",
    "random",
    "re",
    "string",
    "sys",
    "time",
    "typing",
];

/// `my_module` is `MyModule`.
pub fn capitalised(name: &str) -> String {
    let word = |w: &str| w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>();
    name.split('_').map(word).collect()
}

impl<'s> Parser<'s> {
    /// `use std::fs;` and `use serde::{Serialize, Deserialize};`
    pub(super) fn use_of_rust(&mut self, start: usize) -> Option<PResult<Stmt>> {
        if self.peek_at(1).kind != K::Ident || self.peek_at(2).kind != K::P(Punct::ColonColon) {
            return None;
        }

        self.bump(); // use
        let from = self.pos;

        while !is_layout(self.kind()) && self.kind() != K::Eof {
            self.bump();
        }

        let line = self.toks[from..self.pos].to_vec();
        let mut at = 0;
        let mut paths = Vec::new();
        let is_read = self.leaves(&line, &mut at, Vec::new(), &mut paths).is_some() && at == line.len();
        let range = start..self.span_from(start).end;
        let first = self.text_of(&line[0]);

        if matches!(first, "crate" | "super" | "self") {
            let help = "write `use Crate.Order` for the module in `order.nz`";
            self.mistake(range, DOTS, help, Vec::new());
        } else if is_read {
            self.other_use(range, &paths);
        } else {
            self.mistake(range, DOTS, "write `use Rust.std.io.Read`", Vec::new());
        }

        Some(Ok(Stmt::Decl { kind: "foreign", span: self.span_from(start) }))
    }

    /// `import "fmt"` and `import (` with a name on each line
    pub(super) fn at_import_of_go(&self) -> bool {
        let next = self.peek_at(1);
        let after = if next.kind == K::P(Punct::LParen) { self.peek_at(2) } else { next };
        let is_text = after.kind == K::Lit && self.text_of(after).starts_with('"');
        self.at_ident_text("import") && !next.first_on_line && is_text && self.is_no_name()
    }

    /// The edit that leaves out `import math, sys`, whose functions are elsewhere here.
    #[inline(never)]
    pub(super) fn import_of_python(&self, start: usize) -> Vec<(Span, String)> {
        let line: Vec<&Tok> =
            self.toks[self.pos..].iter().take_while(|t| !is_layout(t.kind) && t.kind != K::Eof).collect();
        let is_name = |t: &&&Tok| STANDARD_OF_PYTHON.contains(&self.text_of(t));
        let is_plain = self.text() == "import"
            && line.len() % 2 == 0
            && line.iter().skip(1).step_by(2).all(|t| is_name(&t))
            && line.iter().skip(2).step_by(2).all(|t| t.kind == K::P(Punct::Comma));

        if is_plain {
            self.without_line(&(start..line[line.len() - 1].span.end))
        } else {
            Vec::new()
        }
    }

    #[inline(never)]
    pub(super) fn import_of_go(&mut self, start: usize) -> PResult<Stmt> {
        self.bump(); // import
        let mut names = Vec::new();

        while !is_layout(self.kind()) && self.kind() != K::Eof {
            let t = self.bump();
            names.extend((t.kind == K::Lit).then(|| self.text_of(&t).trim_matches('"')));
        }

        let range = self.span_from(start);
        let has_own = |name: &&str| STANDARD_OF_GO.contains(name);
        let edits = if names.iter().all(has_own) { self.without_line(&range) } else { Vec::new() };
        self.mistake(range.clone(), "imports use `use`, not `import`", IMPORT_HELP, edits);
        Ok(Stmt::Decl { kind: "foreign", span: range })
    }

    /// The edit that leaves out the lines in `range`, and an empty one below them.
    pub(super) fn without_line(&self, range: &Span) -> Vec<(Span, String)> {
        let rest = &self.src[range.end..];
        let breaks = rest.len() - rest.trim_start_matches([' ', '\t', '\r', '\n']).len();
        // What comes next keeps how far it is in.
        let end = rest[..breaks].rfind('\n').map_or(range.end, |at| range.end + at + 1);
        vec![(range.start..end, String::new())]
    }

    /// The module `geometry` or `Geometry` that a `mod` of this file names.
    fn own_module(&self, name: &str) -> Option<&'s str> {
        let mut declared = self.src.lines().filter_map(|line| line.strip_prefix("mod ")).map(str::trim);
        declared.find(|own| *own == name || *own == capitalised(name))
    }

    /// Each name that `a::{b, c::d}` ends with, with its whole path.
    fn leaves(&self, line: &[Tok], at: &mut usize, mut path: Vec<&'s str>, out: &mut Vec<Vec<&'s str>>) -> Option<()> {
        loop {
            let t = line.get(*at)?;
            *at += 1;

            match t.kind {
                K::Ident | K::P(Punct::Star) => path.push(self.text_of(t)),
                K::P(Punct::LBrace) => {
                    while line.get(*at)?.kind != K::P(Punct::RBrace) {
                        self.leaves(line, at, path.clone(), out)?;

                        if line.get(*at)?.kind == K::P(Punct::Comma) {
                            *at += 1;
                        }
                    }

                    *at += 1;
                    return Some(());
                }
                _ => return None,
            }

            if line.get(*at).is_none_or(|t| t.kind != K::P(Punct::ColonColon)) {
                path.pop_if(|last| *last == "self");
                out.push(path);
                return Some(());
            }

            *at += 1;
        }
    }

    fn other_use(&mut self, range: Span, paths: &[Vec<&str>]) {
        let (mut lines, mut names) = (Vec::new(), Vec::new());

        for path in paths {
            let is_of_rust = matches!(path[0], "std" | "core" | "alloc");
            let own = OWN.iter().find(|(name, ..)| is_of_rust && path.last() == Some(name));

            match own {
                Some((_, own, true)) => lines.push(format!("use Nozomi.{own}")),
                Some((name, own, false)) => names.push((*name, *own)),
                None if let Some(own) = self.own_module(path[0]) => {
                    lines.push(format!("use Crate.{own}.{}", path[1..].join(".")));
                }
                None => lines.push(format!("use Rust.{}", path.join("."))),
            }
        }

        let (message, help) = match (&lines[..], &names[..]) {
            ([], [(name, own)]) => {
                (format!("`{name}` needs no `use`"), format!("leave the line out, and write `{own}` where you need it"))
            }
            ([], names) => {
                let own: Vec<String> = names.iter().map(|(_, own)| format!("`{own}`")).collect();
                ("these need no `use`".into(), format!("leave the line out, and write {}", own.join(", ")))
            }
            (lines, names) => {
                let lines: Vec<String> = lines.iter().map(|line| format!("`{line}`")).collect();
                let own: Vec<String> = names.iter().map(|(_, own)| format!("`{own}`")).collect();
                let without = if own.is_empty() { "" } else { &format!(". No `use` is needed for {}", own.join(", ")) };
                (DOTS.to_string(), format!("write {}{without}", lines.join(" and ")))
            }
        };

        self.mistake(range.clone(), &message, &help, vec![(range, lines.join("\n"))]);
    }
}
