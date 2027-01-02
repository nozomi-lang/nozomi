//! For a debugger, each function of the program is in Rust on the lines that it has in Nozomi.
//! These functions are in files of their own, which `rustc` reads with `include!` and takes for the
//! files of the program. So the lines of the machine code are those that people wrote.
//!
//! A function can't come after one that ends on a later line, as the second copy of a generic one
//! does. That one goes into the next file, which has the same name for `rustc`.

use super::needs::words;
use super::parts::{file_name, number_of_file, Part};
use super::{Output, Printer};
use crate::ast::Span;
use crate::lower::source_name;
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::cmp::Reverse;
use std::ffi::OsString;
use std::hash::{Hash, Hasher};
use std::path::Path;

const INLINE: &str = "#[inline]\n";

/// Functions of one file of the program, in the order of their lines.
#[derive(Debug, Hash)]
pub struct Sheet {
    /// The file of the program, as errors show it.
    of: String,
    /// The number of the Rust file that includes it, and its own number there.
    file: usize,
    number: usize,
    /// Where each function is in `source`, and the parts of it that so many new lines replace.
    functions: Vec<(Span, Vec<(Span, usize)>)>,
}

impl Sheet {
    fn name(&self) -> String {
        format!("lines_{}_{}.rs", self.file, self.number)
    }

    /// What `rustc` calls it: `src/nz3-0/../cart.nz`. That is `src/cart.nz` for a debugger, and
    /// still says which one it is: see `runtime/crash.rs`.
    fn shown(&self) -> String {
        let (folder, name) = self.of.rsplit_once('/').map_or(("", &*self.of), |(folder, name)| (folder, name));
        let slash = if self.of.contains('/') { "/" } else { "" };
        format!("{folder}{slash}nz{}-{}/../{name}", self.file, self.number)
    }
}

/// A Rust file of a program, and where its text is from.
#[derive(Debug)]
pub struct File {
    pub name: String,
    pub text: String,
    /// What `rustc` calls it, if that is something else.
    pub shown: Option<String>,
    /// The files that it includes.
    pub sheets: Vec<File>,
    /// The number for the table of calls: of the file, and of the sheet in it.
    number: usize,
    /// From which place it has the text from which one in `source`. What is only in the file has one
    /// place there.
    from: Vec<(usize, usize, bool)>,
}

/// For `rustc` it is the same one wherever its text is from.
impl Hash for File {
    fn hash<H: Hasher>(&self, hasher: &mut H) {
        (&self.name, &self.text, &self.shown, &self.sheets).hash(hasher);
    }
}

impl File {
    fn new(name: String, number: usize) -> File {
        File { name, text: String::new(), shown: None, sheets: Vec::new(), number, from: Vec::new() }
    }

    fn copy(&mut self, source: &str, part: Span) {
        self.from.push((self.text.len(), part.start, true));
        self.text.push_str(&source[part]);
    }

    fn add(&mut self, text: &str, at: usize) {
        self.from.push((self.text.len(), at, false));
        self.text.push_str(text);
    }

    /// Where in `source` a place in the file is.
    fn in_source(&self, at: usize) -> Option<usize> {
        let (start, from, is_copy) = self.from[self.from.partition_point(|f| f.0 <= at).checked_sub(1)?];
        Some(if is_copy { from + at - start } else { from })
    }

    /// The file with this name here or for `rustc`, if it is this one or in it.
    fn find(&self, name: &str) -> Option<&File> {
        let is_it = self.name == name || self.shown.as_deref() == Some(name);
        if is_it {
            Some(self)
        } else {
            self.sheets.iter().find_map(|sheet| sheet.find(name))
        }
    }

    /// Tells `rustc` the names of the files in the folder `work`.
    pub fn names_for_rustc(&self, work: &Path) -> Vec<OsString> {
        let names = self.sheets.iter().filter_map(|sheet| {
            let mut flag = OsString::from("--remap-path-prefix=");
            flag.push(work.join(&sheet.name));
            flag.push("=");
            flag.push(sheet.shown.as_ref()?);
            Some(flag)
        });
        names.collect()
    }

    /// Its text and that of the files that it includes.
    pub fn texts(&self) -> impl Iterator<Item = (&str, &str)> {
        let sheets = self.sheets.iter().map(|sheet| (&*sheet.name, &*sheet.text));
        [(&*self.name, &*self.text)].into_iter().chain(sheets)
    }
}

/// The files of `source`. `files` and `parts` are those of `Output`.
pub(super) fn files_of(source: &str, files: &[(String, usize)], parts: &[Part], sheets: &[Sheet]) -> Vec<File> {
    // What is elsewhere, and what the file has there.
    let mut cuts: Vec<(Span, String)> =
        parts.iter().map(|(_, part)| (part.start - 1..part.end + 1, ";".to_string())).collect();

    for sheet in sheets {
        for (i, (function, _)) in sheet.functions.iter().enumerate() {
            let text = if i == 0 { format!("include!(\"{}\");\n", sheet.name()) } else { String::new() };
            cuts.push((function.clone(), text));
        }
    }

    cuts.sort_by_key(|cut| cut.0.start);

    let file = |name: String, part: Span| {
        let number = number_of_file(&name);
        let mut file = File::new(name, number.unwrap_or(0) << SHEET_BITS);
        let mut at = part.start;

        for (cut, instead) in &cuts[cuts.partition_point(|cut| cut.0.start < part.start)..] {
            if cut.start >= part.end {
                break;
            }

            if cut.start >= at {
                file.copy(source, at..cut.start);
                file.add(instead, cut.start);
                at = cut.end;
            }
        }

        file.copy(source, at..part.end);
        file.sheets = sheets
            .iter()
            .filter(|s| Some(s.file) == number && !s.functions.is_empty())
            .map(|s| sheet(source, s))
            .collect();
        file
    };

    let ends = files.iter().skip(1).map(|f| f.1).chain([source.len()]);
    let roots = files.iter().zip(ends).map(|((name, start), end)| (name.clone(), *start..end));
    let parts = parts.iter().map(|(n, part)| (file_name(*n), part.clone()));
    roots.chain(parts).map(|(name, part)| file(name, part)).collect()
}

/// The number of a file and of a sheet in it are one in the table of calls.
const SHEET_BITS: u32 = 16;
const MOST_SHEETS: usize = (1 << SHEET_BITS) - 1;

fn sheet(source: &str, sheet: &Sheet) -> File {
    let mut file = File::new(sheet.name(), (sheet.file << SHEET_BITS) + sheet.number + 1);
    file.shown = Some(sheet.shown());

    for (function, changes) in &sheet.functions {
        let mut at = function.start;

        for (part, lines) in changes {
            on_one_line(&mut file, source, at..part.start);
            file.add(&"\n".repeat(*lines), part.start);
            at = part.end;
        }

        on_one_line(&mut file, source, at..function.end);
    }

    file
}

fn on_one_line(file: &mut File, source: &str, part: Span) {
    file.from.push((file.text.len(), part.start, true));
    file.text.extend(source[part].chars().map(|c| if c == '\n' { ' ' } else { c }));
}

/// The number of the file in the table of calls, the line and the column of each place in
/// `source`, as `rustc` counts them.
pub(super) fn places(files: &[File]) -> impl Fn(usize) -> (usize, usize, usize) {
    let all: Vec<&File> = files.iter().flat_map(|file| [file].into_iter().chain(&file.sheets)).collect();
    let mut from: Vec<(usize, usize, usize)> = Vec::new();
    let mut lines = Vec::new();

    for (i, file) in all.iter().enumerate() {
        from.extend(file.from.iter().filter(|f| f.2).map(|(at, source, _)| (*source, i, *at)));
        let starts = [0].into_iter().chain(file.text.match_indices('\n').map(|(at, _)| at + 1));
        lines.push((file.number, starts.collect::<Vec<usize>>()));
    }

    from.sort();

    move |place| {
        let (source, i, at) = from[from.partition_point(|f| f.0 <= place) - 1];
        let (number, starts) = &lines[i];
        let at = at + place - source;
        let line = starts.partition_point(|start| *start <= at);
        (*number, line, at - starts[line - 1] + 1)
    }
}

impl Printer<'_> {
    /// Puts the program's own functions on their lines. For a debugger that shows values, their
    /// variables can have the names of the program.
    pub(super) fn lay_out(&mut self, has_values: bool) {
        let files = files_of(&self.out, &self.files_or_main(), &self.parts, &[]);
        let place = places(&files);
        let mut marks: Vec<(usize, Reverse<usize>, &Span)> = self
            .map
            .iter()
            .chain(&self.statements)
            .filter(|(_, span)| !span.is_empty())
            .map(|(at, span)| (at.start, Reverse(at.len()), span))
            .collect();
        marks.sort_by_key(|mark| (mark.0, mark.1));
        // Of those that start at the same place, the largest.
        marks.dedup_by_key(|mark| mark.0);

        let mut functions = Vec::new();

        for (at, span) in &self.functions_at {
            let (of, first, _) = self.sources.line_and_column(span);
            // `rustc` takes the name after the last `=`.
            if !of.contains('=') {
                functions.push((place(at.start).0 >> SHEET_BITS, of, first, at.clone(), span));
            }
        }

        functions.sort_by_key(|(file, of, first, at, _)| (*file, *of, *first, at.start));
        let mut sheets: Vec<Sheet> = Vec::new();
        // The last line of each, and the first sheet of this file of the program and of this Rust file.
        let (mut last_lines, mut same_program, mut same_rust) = (Vec::<usize>::new(), 0, 0);

        for (file, of, first, mut at, span) in functions {
            let Some(texts) = texts_in(&self.out[at.clone()]) else { continue };
            let start = at.start;
            at.start -= if self.out[..start].ends_with(INLINE) { INLINE.len() } else { 0 };

            if sheets.last().is_none_or(|last| last.file != file) {
                (same_program, same_rust) = (sheets.len(), sheets.len());
            } else if sheets.last().is_none_or(|last| last.of != of) {
                same_program = sheets.len();
            }

            let free = last_lines[same_program..].iter().position(|last| *last <= first).map(|i| same_program + i);
            let n = free.unwrap_or(sheets.len());

            if free.is_none() {
                if n - same_rust == MOST_SHEETS {
                    continue;
                }

                sheets.push(Sheet { of: of.to_string(), file, number: n - same_rust, functions: Vec::new() });
                last_lines.push(1);
            }

            let mut line = first;
            let mut changes = vec![(at.start..at.start, first - last_lines[n])];
            let inside = marks.partition_point(|m| m.0 <= start)..marks.partition_point(|m| m.0 < at.end);

            for (place, _, mark) in &marks[inside] {
                let (in_file, wanted, _) = self.sources.line_and_column(mark);
                let inside = place - start;
                let text = texts.partition_point(|text| text.end <= inside);
                let is_in_text = texts.get(text).is_some_and(|text| text.start < inside);

                if in_file == of && wanted > line && !is_in_text {
                    changes.push((*place..*place, wanted - line));
                    line = wanted;
                }
            }

            // What a function drops at its end is on the empty line after it, as with a `}`. Otherwise
            // a debugger would stop twice at the last line, and the second time without the variables.
            if has_values && self.sources.is_empty_line(span, line + 1) {
                let end = without_end(without_end(&self.out[at.clone()])).len();
                changes.push((at.start + end..at.start + end, 1));
                line += 1;
            }

            last_lines[n] = line;

            if has_values {
                for part in endings(&self.out[start..at.end], &texts) {
                    let name = self.out[..start + part.start].rsplit(|c| !is_in_name(c)).next().unwrap_or_default();
                    self.plain_names.insert(name.to_string());
                    changes.push((start + part.start..start + part.end, 0));
                }

                changes.sort_by_key(|(part, _)| (part.start, part.end));
            }

            sheets[n].functions.push((at, changes));
        }

        self.sheets = sheets;
    }

    /// The line and column of each place in `out`, and the number of its file.
    pub(super) fn place_in_files(&self) -> impl Fn(usize) -> (usize, usize, usize) + use<> {
        places(&files_of(&self.out, &self.files_or_main(), &self.parts, &self.sheets))
    }

    fn files_or_main(&self) -> Vec<(String, usize)> {
        if self.files.is_empty() {
            vec![("main.rs".into(), 0)]
        } else {
            self.files.clone()
        }
    }
}

/// Where the text literals of some Rust code are, and the single characters. `None` if it can't be
/// on one line.
fn texts_in(code: &str) -> Option<Vec<Span>> {
    let bytes = code.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;

    while at < bytes.len() {
        let start = at;
        at += 1;

        match bytes[start] {
            b'/' if bytes.get(at) == Some(&b'/') => return None,
            b'"' => {
                let before = code[..start].trim_end_matches('#');
                let signs = &code[before.len()..start];
                let is_raw = before.ends_with('r') && !before[..before.len() - 1].ends_with(is_in_name)
                    || before.ends_with("br")
                    || before.ends_with("cr");

                if is_raw {
                    at += code[at..].find(&format!("\"{signs}"))? + 1 + signs.len();
                } else {
                    while *bytes.get(at)? != b'"' {
                        at += if bytes[at] == b'\\' { 2 } else { 1 };
                    }

                    at += 1;
                }
            }
            b'\'' => {
                let mut chars = code[at..].chars();
                let first = chars.next()?;

                match first {
                    '\\' => at += 2 + code.get(at + 2..)?.find('\'')? + 1,
                    _ if chars.next() == Some('\'') => at += first.len_utf8() + 1,
                    // The name of a loop or a lifetime.
                    _ => continue,
                }
            }
            _ => continue,
        }

        if code[start..at].contains('\n') {
            return None;
        }

        found.push(start..at);
    }

    Some(found)
}

fn without_end(code: &str) -> &str {
    let code = code.trim_end();
    code.strip_suffix('}').unwrap_or(code)
}

/// The `_2` of each `price_2` in a function whose variable can be `price`, as in the program.
fn endings(code: &str, texts: &[Span]) -> Vec<Span> {
    let mut all: HashMap<&str, Variable> = HashMap::new();
    // What has a name without a number itself.
    let mut taken: HashSet<&str> = KEYWORDS.iter().copied().collect();
    let between = [0].into_iter().chain(texts.iter().map(|text| text.end));
    let between = between.zip(texts.iter().map(|text| text.start).chain([code.len()]));

    for (start, end) in between {
        for word in words(&code[start..end]) {
            let at = word.as_ptr() as usize - code.as_ptr() as usize;
            let before = code[..at].trim_end();

            if source_name(word).is_none_or(|name| !name.starts_with(char::is_lowercase)) {
                if !before.ends_with("::") && !before.ends_with('.') {
                    taken.insert(word);
                }

                continue;
            }

            // Only a variable is made like this, and nothing before it can have its name.
            let is_made = || [" mut", "(mut", "|mut", " ref"].iter().any(|made| before.ends_with(made));
            let variable = all.entry(word).or_insert_with(|| Variable { is_made: is_made(), places: Vec::new() });
            variable.places.push(at..at + word.len());
        }
    }

    // Nor `x_2` while another variable is still called that: the program has both an `x` and an `x_2`.
    taken.extend(all.keys());
    let is_in_text = |name: &str| texts.iter().any(|text| code[text.clone()].contains(&format!("{{{name}")));
    let mut made: Vec<(&str, Variable)> = all.into_iter().filter(|(_, variable)| variable.is_made).collect();
    made.sort_by_key(|(_, variable)| variable.places[0].start);
    // Where the last variable with this name is needed.
    let mut last: HashMap<&str, usize> = HashMap::new();
    let mut found = Vec::new();

    for (word, Variable { places, .. }) in made {
        let Some(name) = source_name(word).filter(|name| !taken.contains(name)) else { continue };

        // In `let price = price * 2`, the second one is still the one before.
        if last.get(name).is_some_and(|last| *last > end_of_let(code, texts, places[0].start)) || is_in_text(word) {
            continue;
        }

        last.insert(name, places[places.len() - 1].start);
        found.extend(places.into_iter().map(|at| at.start + name.len()..at.end));
    }

    found
}

struct Variable {
    is_made: bool,
    places: Vec<Span>,
}

/// Where the `let` ends that makes this variable, or its place if nothing like that does.
fn end_of_let(code: &str, texts: &[Span], variable: usize) -> usize {
    if !code[..variable].ends_with("let mut ") {
        return variable;
    }

    let mut depth = 0;
    let mut at = variable;

    while at < code.len() {
        let text = texts.partition_point(|text| text.end <= at);

        if let Some(text) = texts.get(text).filter(|text| text.start <= at) {
            at = text.end;
            continue;
        }

        match code.as_bytes()[at] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b';' if depth == 0 => return at,
            _ => {}
        }

        if depth < 0 {
            return variable;
        }

        at += 1;
    }

    variable
}

/// The words of Rust that can't be a name.
const KEYWORDS: [&str; 53] = [
    "Self", "_", "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate", "do",
    "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro",
    "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return", "self", "static", "struct", "super",
    "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

fn is_in_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Output {
    /// Its files. The first one is the one that `rustc` gets.
    pub fn files(&self) -> Vec<File> {
        files_of(&self.source, &self.files, &self.parts, &self.sheets)
    }

    /// The same without files for the lines of the program.
    pub(super) fn files_as_printed(&self) -> Vec<File> {
        files_of(&self.source, &self.files, &self.parts, &[])
    }

    /// Two programs with the same one have the same machine code and the same lines.
    pub fn identity(&self) -> String {
        if self.sheets.is_empty() {
            return self.source.clone();
        }

        format!("{}{:?}{:?}", self.source, self.sheets, self.folder())
    }

    /// The names of the files start in the current folder, if one doesn't start at `/`.
    pub(crate) fn folder(&self) -> Option<std::path::PathBuf> {
        let is_here = self.sheets.iter().any(|sheet| !Path::new(&sheet.of).is_absolute());
        is_here.then(|| std::env::current_dir().ok()).flatten()
    }
}

/// Where in `source` a place in one of the files is.
pub(crate) fn in_source(files: &[File], name: &str, at: usize) -> Option<usize> {
    files.iter().find_map(|file| file.find(name))?.in_source(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_the_texts() {
        let found =
            |code: &str| texts_in(code).map(|all| all.into_iter().map(|at| code[at].to_string()).collect::<Vec<_>>());
        let code = r####"a("x\"y", 'b', '\'', '\u{1F}', '"', r#"c"d"#, 'outer: loop {}, for"e")"####;
        let all = [r#""x\"y""#, "'b'", r"'\''", r"'\u{1F}'", "'\"'", r##""c"d"#"##, "\"e\""];
        assert_eq!(found(code).unwrap(), all);
        assert_eq!(found("a \"b\nc\""), None);
        assert_eq!(found("a // b"), None);
    }

    #[test]
    fn variables_get_their_names_back_where_they_are_clear() {
        let plain = |code: &str| {
            let (mut text, mut at) = (String::new(), 0);
            let mut all = endings(code, &texts_in(code).unwrap());
            all.sort_by_key(|part| part.start);

            for part in all {
                text += &code[at..part.start];
                at = part.end;
            }

            text + &code[at..]
        };
        let same = |code: &str| assert_eq!(plain(code), code);

        let code = "fn f_1(mut a_1: u8) { let mut b_2: u8 = g_7(a_1); let c3 = S_1 { f_x_1: b_2, }; c3.f_x_1 }";
        assert_eq!(plain(code), "fn f_1(mut a: u8) { let mut b: u8 = g_7(a); let c3 = S_1 { f_x_1: b, }; c3.f_x_1 }");
        // One after another, and one that the last one makes.
        let code = "{ let mut a_1 = 1; k(a_1); } { let mut a_2 = \"a_2;\"; let mut a_3 = { k(a_2); a_2 }; k(a_3) }";
        assert_eq!(plain(code), "{ let mut a = 1; k(a); } { let mut a = \"a_2;\"; let mut a = { k(a); a }; k(a) }");
        // The first one is still needed.
        let code = "let mut a_1 = 1; { let mut a_2 = 2; k(a_2); } k(a_1)";
        assert_eq!(plain(code), "let mut a = 1; { let mut a_2 = 2; k(a_2); } k(a)");
        same("fn f_1<'a>(b: &'a mut Held_1) { let c: &'a mut Held_1 = b; }");
        // The `x_2` of the program is `x_2_3`, and its `x` needs both endings here.
        let code = "let mut x_1 = 1; { let mut x_2 = 2; let mut x_2_3 = 3; k(x_2, x_2_3); } k(x_1)";
        assert_eq!(plain(code), "let mut x = 1; { let mut x_2 = 2; let mut x_2_3 = 3; k(x_2, x_2_3); } k(x)");
        // Something else has the name.
        same("let mut text_1 = 1; let text = 2; k(text_1)");
        same("let mut type_1 = 1; k(type_1, arg_2_)");
        same("let mut a_1 = 1; k(\"{a_1}\")");
        assert_eq!(plain("let mut text_1 = nz::text(x.text); k(text_1)"), "let mut text = nz::text(x.text); k(text)");
    }
}
