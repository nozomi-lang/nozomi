//! The files of the Rust that a program becomes. The functions of a big program are in
//! modules, and each module is a file: `rustc` optimizes modules at the same time, and some
//! of its checks read a file again for every place that they look at.

use super::{Output, Printer};
use crate::ast::Span;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// A program with so many functions is one module, because that builds fast enough.
const FEW_FUNCTIONS: usize = 250;
/// `rustc` makes 16 units of the modules. With more modules than that, the units take
/// about as long as each other.
const MOST_PARTS: usize = 64;
/// In bytes, as the others.
const LEAST_PART: usize = 32_000;
/// `rustc` can put a smaller function than this into those that call it, also in other modules.
const SMALL: usize = 1_500;

/// Line 5 of the first part is this and 5 in the table of calls. See `runtime/calls.rs`.
const LINES_OF_FILE: usize = 1 << 24;

/// Are the functions of a program in modules, if there are so many?
pub fn has_parts(functions: usize) -> bool {
    functions > FEW_FUNCTIONS
}

impl Printer<'_> {
    /// Puts the functions into modules. `functions` is where each is in `out`, one right
    /// after another.
    pub(super) fn divide(&mut self, functions: &[Span]) {
        let (Some(first), Some(last)) = (functions.first(), functions.last()) else { return };
        let size: usize = (last.end - first.start).div_ceil(MOST_PARTS).max(LEAST_PART);
        let text = self.out.split_off(first.start);
        let mut now_at = vec![0; functions.len()];

        for part in self.groups(&text, functions, size) {
            // `main` stays with the types: `rustc` makes better code of a program's
            // busiest loops there.
            let is_module = !part.iter().any(|i| self.program.fns[*i].name == self.program.main);
            let n = self.parts.len();

            if is_module {
                self.out.push_str(&format!("use part_{n}::*;\nmod part_{n} {{"));
            }

            let start = self.out.len();

            if is_module {
                self.out.push_str("\nuse super::*;\n\n");
            }

            for i in part {
                let function = &text[functions[i].start - first.start..functions[i].end - first.start];

                if function.len() < SMALL && !function.starts_with("#[inline") {
                    self.out.push_str("#[inline]\n");
                }

                now_at[i] = self.out.len();
                self.out.push_str(function);
            }

            if is_module {
                self.parts.push(start..self.out.len());
                self.out.push_str("}\n\n");
            }
        }

        let moved = |at: usize| match functions.partition_point(|f| f.start <= at).checked_sub(1) {
            Some(i) => now_at[i] + at - functions[i].start,
            None => at,
        };
        let spans = self.map.iter_mut().chain(&mut self.lent).chain(&mut self.rust_calls).map(|s| &mut s.0);
        spans.for_each(|s| *s = moved(s.start)..moved(s.start) + s.len());
        self.calls.iter_mut().for_each(|call| call.0 = moved(call.0));
    }
    /// The functions of each module. If only one function calls another, they stay together:
    /// `rustc` can then make one of them, as it does in a small program.
    fn groups(&self, text: &str, functions: &[Span], size: usize) -> Vec<Vec<usize>> {
        let all = &self.program.fns;
        let numbers: HashMap<&str, usize> = all.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
        let named = |text: &str| -> Vec<usize> {
            let words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
            words.filter_map(|word| numbers.get(word).copied()).collect()
        };
        let start = functions[0].start;
        let mut callers: Vec<HashSet<Option<usize>>> = vec![HashSet::new(); functions.len()];
        // The code before the functions stays out of the modules, and so does what starts them.
        let mut found: Vec<(Option<usize>, usize)> = named(&self.out).into_iter().map(|f| (None, f)).collect();
        let starts = |name: &String| *name == self.program.main || self.program.tests.contains(name);
        found.extend(all.iter().enumerate().filter(|(_, f)| starts(&f.name)).map(|(i, _)| (None, i)));

        let mut order: Vec<usize> = Vec::new();

        // `rustc` leaves out what nobody needs, so that calls nothing.
        while let Some((caller, i)) = found.pop() {
            if callers[i].is_empty() {
                order.push(i);
                let f = &functions[i];
                let called = named(&text[f.start - start..f.end - start]);
                found.extend(called.into_iter().filter(|c| *c != i).map(|c| (Some(i), c)));
            }

            callers[i].insert(caller);
        }

        let mut with_callees: Vec<(Vec<usize>, usize)> = vec![(Vec::new(), 0); functions.len()];
        let mut parts: Vec<Vec<usize>> = Vec::new();
        let mut left = 0;

        // The only caller of a function was found before it.
        for i in order.into_iter().rev() {
            let (mut group, mut bytes) = std::mem::take(&mut with_callees[i]);
            group.push(i);
            bytes += functions[i].len();
            let only = callers[i].iter().next().copied().flatten().filter(|_| callers[i].len() == 1);

            if let Some(caller) = only.filter(|c| with_callees[*c].1 + bytes + functions[*c].len() <= size) {
                with_callees[caller].0.append(&mut group);
                with_callees[caller].1 += bytes;
            } else if bytes <= left {
                parts.last_mut().expect("it has bytes left").append(&mut group);
                left -= bytes;
            } else {
                parts.push(group);
                left = size.saturating_sub(bytes);
            }
        }

        let unused = (0..functions.len()).filter(|i| callers[*i].is_empty());

        match parts.first_mut() {
            Some(first) => first.extend(unused),
            None => parts.push(unused.collect()),
        }

        parts
    }
    /// The line and column of each place in `out`, as `rustc` counts them in the files.
    pub(super) fn place_in_files(&self) -> impl Fn(usize) -> (usize, usize) {
        let mut starts: Vec<usize> = vec![0];
        starts.extend(self.out.match_indices('\n').map(|(i, _)| i + 1));
        let line_at = move |at: usize| {
            let line = starts.partition_point(|s| *s <= at);
            (line, at - starts[line - 1] + 1)
        };
        // Each part, its first line, and how many lines `main.rs` has less after it.
        let mut left_out = 0;
        let parts = self.parts.iter().map(|part| {
            let first = line_at(part.start).0;
            left_out += line_at(part.end).0 - first;
            (part.clone(), first, left_out)
        });
        let parts: Vec<_> = parts.collect();

        move |at| {
            let (line, column) = line_at(at);
            let n = parts.partition_point(|(part, ..)| part.start <= at);

            match n.checked_sub(1).map(|last| &parts[last]) {
                None => (line, column),
                Some((part, first, _)) if at < part.end => (n * LINES_OF_FILE + line - first + 1, column),
                Some((_, _, left_out)) => (line - left_out, column),
            }
        }
    }
}

impl Output {
    /// The name and the text of each file.
    pub fn files(&self) -> Vec<(String, Cow<'_, str>)> {
        let ends = self.files.iter().skip(1).map(|f| f.1).chain([self.source.len()]);
        let files = self.files.iter().zip(ends).map(|((name, start), end)| {
            let text =
                if self.parts.is_empty() { self.source[*start..end].into() } else { self.without_parts().into() };
            (name.to_string(), text)
        });
        let parts = self.parts.iter().enumerate();
        files.chain(parts.map(|(n, part)| (format!("part_{n}.rs"), self.source[part.clone()].into()))).collect()
    }
    pub(crate) fn is_divided(&self) -> bool {
        !self.parts.is_empty()
    }
    /// With `mod part_0 ;` for `mod part_0 { … }`.
    fn without_parts(&self) -> String {
        let mut text = String::new();
        let mut at = 0;

        for part in &self.parts {
            text.push_str(&self.source[at..part.start - 1]);
            text.push(';');
            at = part.end + 1;
        }

        text + &self.source[at..]
    }
    /// Where in `source` a place in one of the files is.
    pub(crate) fn in_source(&self, file: &str, at: usize) -> Option<usize> {
        if let Some((_, start)) = self.files.iter().find(|f| f.0 == file) {
            // Each part before it became a `;`.
            let after = |at: usize, part: &Span| if at < part.start { at } else { at + part.len() + 1 };
            return Some(self.parts.iter().fold(start + at, after));
        }

        let n: usize = file.strip_prefix("part_")?.strip_suffix(".rs")?.parse().ok()?;
        Some(self.parts.get(n)?.start + at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_place_is_found_again() {
        let source = "a\nmod part_0 {\nb\n}\nc\nmod part_1 {\nd\ne\n}\nf\n";
        let body = |from: &str, to: &str| source.find(from).unwrap() - 1..source.find(to).unwrap() + 2;
        let out = Output {
            source: source.into(),
            files: vec![("main.rs", 0)],
            parts: vec![body("b\n", "b\n"), body("d\n", "e\n")],
            map: vec![],
            statements: vec![],
            uses_crates: false,
            lent: vec![],
            attributes: vec![],
        };
        let files = out.files();
        let texts: Vec<(&str, &str)> = files.iter().map(|(name, text)| (name.as_str(), &**text)).collect();
        let main = "a\nmod part_0 ;\nc\nmod part_1 ;\nf\n";
        assert_eq!(texts, [("main.rs", main), ("part_0.rs", "\nb\n"), ("part_1.rs", "\nd\ne\n")]);

        for (name, text) in &files {
            for (at, c) in text.char_indices().filter(|(_, c)| c.is_alphanumeric()) {
                assert!(source[out.in_source(name, at).unwrap()..].starts_with(c), "{name} {at}");
            }
        }

        assert_eq!(out.in_source("part_2.rs", 0), None);
        assert_eq!(out.in_source("lib.rs", 0), None);
    }
}
