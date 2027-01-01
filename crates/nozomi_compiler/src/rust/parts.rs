//! The files of the Rust that a program becomes. The functions of a big program are in
//! modules, and each module is a file: `rustc` optimizes modules at the same time, and some
//! of its checks read a file again for every place that they look at.
//!
//! A debug build compiles again what has another name, module or line than the last time. So
//! which functions are in a module, and its number, depend only on the functions near them,
//! and the runtime has a file of its own.

use super::apart::named;
use super::{runtime_crate, Output, Printer, BESIDE_RUNTIME};
use crate::ast::Span;
use crate::core::Program;
use nozomi_syntax::table::{HashSet, New};
use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};

/// A program with so many functions is one module, because that builds fast enough.
const FEW_FUNCTIONS: usize = 250;
/// But not if it has more than this without those of the library. `rustc` would wait for that one
/// module at the end, and a release build would take a sixth to two fifths longer. A program with
/// fewer spends its time in the library, and some are 10% slower in modules.
const FEW_OWN_FUNCTIONS: usize = 45;
/// `rustc` makes 16 units of the modules. With more modules than that, the units take
/// about as long as each other.
const MOST_PARTS: usize = 64;
/// In bytes, as the others.
pub(super) const LEAST_PART: usize = 32_000;
/// In a debug build there are more: see `rust/apart.rs`. A `u32` has room for the lines of 1023.
const MOST_NUMBERS: usize = 255;
/// `rustc` can put a smaller function than this into those that call it, also in other modules.
/// It then optimizes the function again in each of them.
const SMALL: usize = 1_500;
/// The same for a function of a big program itself, which has too many of them. In a smaller one
/// this limit would make a parser of Markdown 5% slower. For the library it always would: without
/// the functions of a Map, a loop that counts words is 10% slower, and one that counts numbers 30%.
const SMALL_IN_BIG: usize = 250;

/// Line 5 of the first part is this and 5 in the table of calls. See `runtime/crash.rs`.
const LINES_OF_FILE: usize = 1 << 22;

/// The number of a module and what is in it, or `None` for the runtime.
pub(super) type Part = (Option<usize>, Span);

/// The same for a name every time.
pub(super) fn number_of(name: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    hasher.finish()
}

/// Are the functions of this program in modules?
pub fn has_parts(p: &Program) -> bool {
    is_big(p) || p.fns.iter().filter(|f| f.written.is_some()).count() > FEW_OWN_FUNCTIONS
}

fn is_big(p: &Program) -> bool {
    p.fns.len() > FEW_FUNCTIONS
}

impl Printer<'_> {
    /// Puts the functions into modules. `functions` is where each is in `out`, one right
    /// after another.
    pub(super) fn divide(&mut self, functions: &[Span]) {
        let (Some(first), Some(last)) = (functions.first(), functions.last()) else { return };
        // It stays the same while a program grows a little.
        let shares = (last.end - first.start).div_ceil(MOST_PARTS).div_ceil(LEAST_PART);
        let size = shares.next_power_of_two() * LEAST_PART;
        let text = self.out.split_off(first.start);
        let mut now_at = vec![0; functions.len()];

        let is_big = is_big(self.program);
        let numbers = self.numbers_of_functions();
        let texts = functions.iter().map(|f| &text[f.start - first.start..f.end - first.start]);
        let calls: Vec<Vec<usize>> = texts.map(|text| named(&numbers, text).collect()).collect();

        for (named, part) in self.groups(&calls, functions, size) {
            // `main` stays with the types: `rustc` makes better code of a program's
            // busiest loops there.
            let is_module = !part.iter().any(|i| self.program.fns[*i].name == self.program.main);
            let n = self.free_number(&self.program.fns[named].name);

            if is_module {
                self.out.push_str(&format!("use part_{n}::*;\nmod part_{n} {{"));
            }

            let start = self.out.len();

            if is_module {
                self.out.push_str("\nuse super::*;\n\n");
            }

            for i in part {
                let function = &text[functions[i].start - first.start..functions[i].end - first.start];

                let is_own = self.program.fns[i].written.is_some();
                let small = if is_own && is_big { SMALL_IN_BIG } else { SMALL };

                if function.len() < small && !function.starts_with("#[inline") {
                    self.out.push_str("#[inline]\n");
                }

                now_at[i] = self.out.len();
                self.out.push_str(function);
            }

            if is_module {
                self.parts.push((Some(n), start..self.out.len()));
                self.out.push_str("}\n\n");
            }
        }

        self.move_places(functions, &now_at);
    }
    /// The functions are somewhere else now.
    pub(super) fn move_places(&mut self, functions: &[Span], now_at: &[usize]) {
        let moved = |at: usize| match functions.partition_point(|f| f.start <= at).checked_sub(1) {
            Some(i) => now_at[i] + at - functions[i].start,
            None => at,
        };
        let spans = self
            .map
            .iter_mut()
            .chain(&mut self.statements)
            .chain(&mut self.lent)
            .chain(&mut self.rust_calls)
            .map(|s| &mut s.0);
        spans.for_each(|s| *s = moved(s.start)..moved(s.start) + s.len());
        self.calls.iter_mut().for_each(|call| call.0 = moved(call.0));
    }
    /// Takes these functions out, which are in order.
    pub(super) fn leave_out(&mut self, functions: impl Iterator<Item = Span>) {
        let code = std::mem::take(&mut self.out);
        let (mut stays, mut now_at, mut end) = (Vec::new(), Vec::new(), 0);

        for out in functions.chain([code.len()..code.len()]) {
            stays.push(end..out.start);
            now_at.push(self.out.len());
            self.out.push_str(&code[end..out.start]);
            end = out.end;
        }

        let is_here = |at: usize| at < stays[stays.partition_point(|s| s.start <= at) - 1].end;
        self.map.retain(|(at, _)| is_here(at.start));
        self.statements.retain(|(at, _)| is_here(at.start));
        self.lent.retain(|(at, _)| is_here(at.start));
        self.rust_calls.retain(|(at, _)| is_here(at.start));
        self.calls.retain(|call| is_here(call.0));
        self.move_places(&stays, &now_at);
    }
    /// The number of a part, from the name of a function in it.
    fn free_number(&self, name: &str) -> usize {
        let first = number_of(name) as usize % MOST_NUMBERS;
        let mut numbers = (first..MOST_NUMBERS).chain(0..first);
        let is_free = |n: &usize| self.parts.iter().all(|(number, _)| *number != Some(*n));
        numbers.find(is_free).expect("a program has fewer parts than numbers")
    }
    /// The functions of each module, and the one that it gets its number from. `calls` has the
    /// functions that each one names. If only one function calls another, they stay together:
    /// `rustc` can then make one of them, as it does in a small program.
    pub(super) fn groups(&self, calls: &[Vec<usize>], functions: &[Span], size: usize) -> Vec<(usize, Vec<usize>)> {
        let all = &self.program.fns;
        let mut callers: Vec<HashSet<Option<usize>>> = vec![HashSet::new(); functions.len()];
        // The code before the functions stays out of the modules, and so does what starts them.
        let mut found: Vec<(Option<usize>, usize)> =
            named(&self.numbers_of_functions(), &self.out).map(|f| (None, f)).collect();
        let starts = |name: &String| *name == self.program.main || self.program.tests.contains(name);
        found.extend(all.iter().enumerate().filter(|(_, f)| starts(&f.name)).map(|(i, _)| (None, i)));

        let mut order: Vec<usize> = Vec::new();

        // `rustc` leaves out what nobody needs, so that calls nothing.
        while let Some((caller, i)) = found.pop() {
            if callers[i].is_empty() {
                order.push(i);
                found.extend(calls[i].iter().filter(|c| **c != i).map(|c| (Some(i), *c)));
            }

            callers[i].insert(caller);
        }

        let mut with_callees: Vec<(Vec<usize>, usize)> = vec![(Vec::new(), 0); functions.len()];
        let mut parts: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut filled = 0;

        // The only caller of a function was found before it.
        for i in order.into_iter().rev() {
            let (mut group, mut bytes) = std::mem::take(&mut with_callees[i]);
            group.push(i);
            bytes += functions[i].len();
            let only = callers[i].iter().next().copied().flatten().filter(|_| callers[i].len() == 1);

            if let Some(caller) = only.filter(|c| with_callees[*c].1 + bytes + functions[*c].len() <= size) {
                with_callees[caller].0.append(&mut group);
                with_callees[caller].1 += bytes;
                continue;
            }

            // Only the names say where a part ends, or a change here moves the ends of the next
            // parts too. That gives parts of about `size`: each byte is an end with that chance.
            let is_named = number_of(&all[i].name) as usize % size < bytes;
            // `main` is alone with what only it calls, because it gets no module.
            let is_main = all[i].name == self.program.main;
            let is_end = is_main || is_named && filled >= size / 4 || filled + bytes > size * 3;

            match parts.last_mut().filter(|_| !is_end) {
                Some((_, part)) => {
                    part.append(&mut group);
                    filled += bytes;
                }
                None => {
                    parts.push((i, group));
                    filled = bytes;
                }
            }
        }

        let unused = (0..functions.len()).filter(|i| callers[*i].is_empty());

        match parts.first_mut() {
            Some((_, first)) => first.extend(unused),
            None => parts.push((0, unused.collect())),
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
        // Each file of a debug build in pieces, its first line, and the number of that line.
        let files = self.files.iter().map(|(name, start)| (*start, line_at(*start).0, first_line(name)));
        let files: Vec<_> = files.collect();
        // Each part, its first line, and how many lines `main.rs` has less after it.
        let mut left_out = 0;
        let parts = self.parts.iter().map(|(number, part)| {
            let first = line_at(part.start).0;
            left_out += line_at(part.end).0 - first;
            (part.clone(), number.map_or(0, |n| (n + 1) * LINES_OF_FILE), first, left_out)
        });
        let parts: Vec<_> = parts.collect();

        move |at| {
            let (line, column) = line_at(at);

            if let Some((_, first, number)) = files.partition_point(|f| f.0 <= at).checked_sub(1).map(|i| files[i]) {
                return (number + line - first, column);
            }

            let n = parts.partition_point(|(part, ..)| part.start <= at);

            match n.checked_sub(1).map(|last| &parts[last]) {
                None => (line, column),
                Some((part, lines, first, _)) if at < part.end => (lines + line - first + 1, column),
                Some((.., left_out)) => (line - left_out, column),
            }
        }
    }
}

pub(super) fn file_name(number: Option<usize>) -> String {
    number.map_or("nz.rs".into(), |n| format!("part_{n}.rs"))
}

/// The number of the first line of a file, in the table of calls.
fn first_line(file: &str) -> usize {
    let number = file.strip_prefix("part_").and_then(|n| n.strip_suffix(".rs")?.parse::<usize>().ok());
    number.map_or(0, |n| (n + 1) * LINES_OF_FILE) + 1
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
        let parts = self.parts.iter();
        files.chain(parts.map(|(n, part)| (file_name(*n), self.source[part.clone()].into()))).collect()
    }
    /// The text of the main file for a program that is linked to the crate in `runtime_crate.rs`.
    pub(crate) fn beside_runtime_crate(main: &str) -> Option<String> {
        Some(format!("{}{BESIDE_RUNTIME}", main.strip_suffix(&runtime_crate())?))
    }
    pub(crate) fn is_divided(&self) -> bool {
        !self.parts.is_empty()
    }
    /// With `mod part_0 ;` for `mod part_0 { … }`.
    fn without_parts(&self) -> String {
        let mut text = String::new();
        let mut at = 0;

        for (_, part) in &self.parts {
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
            let after = |at: usize, (_, part): &Part| if at < part.start { at } else { at + part.len() + 1 };
            return Some(self.parts.iter().fold(start + at, after));
        }

        Some(self.parts.iter().find(|(n, _)| file_name(*n) == file)?.1.start + at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_place_is_found_again() {
        let source = "a\nmod part_7 {\nb\n}\nc\nmod nz {\nd\ne\n}\nf\n";
        let body = |from: &str, to: &str| source.find(from).unwrap() - 1..source.find(to).unwrap() + 2;
        let out = Output {
            source: source.into(),
            files: vec![("main.rs".into(), 0)],
            parts: vec![(Some(7), body("b\n", "b\n")), (None, body("d\n", "e\n"))],
            map: vec![],
            statements: vec![],
            uses_crates: false,
            with_default: vec![],
            lent: vec![],
            attributes: vec![],
            needs: Default::default(),
            shared: vec![],
        };
        let files = out.files();
        let texts: Vec<(&str, &str)> = files.iter().map(|(name, text)| (name.as_str(), &**text)).collect();
        let main = "a\nmod part_7 ;\nc\nmod nz ;\nf\n";
        assert_eq!(texts, [("main.rs", main), ("part_7.rs", "\nb\n"), ("nz.rs", "\nd\ne\n")]);

        for (name, text) in &files {
            for (at, c) in text.char_indices().filter(|(_, c)| c.is_alphanumeric()) {
                assert!(source[out.in_source(name, at).unwrap()..].starts_with(c), "{name} {at}");
            }
        }

        assert_eq!(out.in_source("part_2.rs", 0), None);
        assert_eq!(out.in_source("lib.rs", 0), None);
    }
}
