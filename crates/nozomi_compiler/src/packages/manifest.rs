//! Changes to the text of a `package.toml`. All other lines stay as they are, with their
//! comments and spaces.

use super::{outside, without_comment};
use std::ops::Range;

/// The two tables that list what a package needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Table {
    Packages,
    Crates,
}

impl Table {
    pub fn name(self) -> &'static str {
        match self {
            Table::Packages => "dependencies",
            Table::Crates => "rust",
        }
    }
}

/// What a table has under one name, or a part of it: `regex = "1"`, or `[rust.regex]` and
/// the lines under it.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub table: Table,
    pub name: String,
    lines: Range<usize>,
    /// `regex = "1"`, below the header of the table.
    is_inside: bool,
}

fn bare(line: &str) -> &str {
    without_comment(line).trim()
}
/// `rust` of `[rust]`.
fn header(line: &str) -> Option<&str> {
    Some(bare(line).strip_prefix('[')?.trim_matches(['[', ']']).trim())
}
/// How many brackets stay open after this line.
fn opened(line: &str) -> isize {
    let line = without_comment(line);
    let count = |c: char| outside(line, c).len() as isize;
    count('[') + count('{') - count(']') - count('}')
}

pub fn entries(manifest: &str) -> Vec<Entry> {
    let mut all: Vec<Entry> = Vec::new();
    // The table around a line, and whether that is `[rust.regex]`.
    let (mut table, mut is_one, mut open) = (None, false, 0);

    for (i, line) in manifest.lines().enumerate() {
        if open > 0 {
            open += opened(line);

            if let (Some(_), Some(last)) = (table, all.last_mut()) {
                last.lines.end = i + 1;
            }

            continue;
        }

        if bare(line).is_empty() {
            continue;
        }

        if let Some(name) = header(line) {
            let (first, rest) = name.split_once('.').map_or((name, None), |(a, b)| (a.trim(), Some(b)));
            table = [Table::Packages, Table::Crates].into_iter().find(|t| t.name() == first);
            is_one = rest.is_some();

            if let (Some(table), Some(rest)) = (table, rest) {
                all.push(Entry { table, name: key(rest), lines: i..i + 1, is_inside: false });
            }

            continue;
        }

        open = opened(line);

        match (table, all.last_mut()) {
            (Some(_), Some(last)) if is_one => last.lines.end = i + 1,
            (Some(table), _) if !is_one => {
                all.push(Entry { table, name: key(bare(line)), lines: i..i + 1, is_inside: true })
            }
            _ => {}
        }
    }

    all
}
/// `regex` of `regex.version = "1"`.
fn key(line: &str) -> String {
    line.split(['=', '.']).next().unwrap_or_default().trim().trim_matches(['"', '\'']).to_string()
}

/// The last line that starts what a table has under this name, without its comment.
pub fn place_of(manifest: &str, table: Table, name: &str) -> Range<usize> {
    let Some(entry) = entries(manifest).into_iter().rfind(|e| e.table == table && e.name == name) else { return 0..0 };
    let mut lines = manifest.split_inclusive('\n');
    let start: usize = lines.by_ref().take(entry.lines.start).map(str::len).sum();
    let line = without_comment(lines.next().unwrap_or_default());
    let start = start + line.len() - line.trim_start().len();
    start..start + line.trim().len()
}

/// The manifest with one more line in a table, after the last one there.
pub fn with(manifest: &str, table: Table, line: &str) -> String {
    let end = if manifest.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = manifest.split_inclusive('\n').collect();
    let last = entries(manifest).into_iter().rfind(|e| e.table == table && e.is_inside).map(|e| e.lines.end);
    let below = || Some(lines.iter().position(|l| header(l) == Some(table.name()))? + 1);
    let at = last.or_else(below);
    let new = format!("{line}{end}");

    if let Some(at) = at {
        let has_end = lines[at - 1].ends_with('\n');
        lines.insert(at, if has_end { "" } else { end });
        lines.insert(at + 1, &new);
        return lines.concat();
    }

    let gap = match manifest {
        "" => String::new(),
        text if text.ends_with(&format!("{end}{end}")) => String::new(),
        text if text.ends_with('\n') => end.to_string(),
        _ => end.repeat(2),
    };
    format!("{manifest}{gap}[{}]{end}{new}", table.name())
}

/// The manifest without what a table has under this name.
pub fn without(manifest: &str, table: Table, name: &str) -> String {
    let mut lines: Vec<&str> = manifest.split_inclusive('\n').collect();
    let entries = entries(manifest).into_iter().filter(|e| e.table == table && e.name == name);

    for entry in entries.collect::<Vec<_>>().into_iter().rev() {
        remove(&mut lines, entry.lines);
    }

    // A table with nothing in it goes too.
    if let Some(at) = lines.iter().position(|l| header(l) == Some(table.name())) {
        let next = lines[at + 1..].iter().find(|l| !l.trim().is_empty());

        if next.is_none_or(|l| header(l).is_some()) {
            remove(&mut lines, at..at + 1);
        }
    }

    lines.concat()
}
/// Removes lines, and an empty one if there would be two of them, or one at an end.
fn remove(lines: &mut Vec<&str>, range: Range<usize>) {
    let at = range.start;
    lines.drain(range);
    let is_empty = |i: Option<usize>| i.and_then(|i| lines.get(i)).is_none_or(|l| l.trim().is_empty());

    match (is_empty(at.checked_sub(1)), is_empty(Some(at))) {
        (true, true) if at < lines.len() => _ = lines.remove(at),
        (true, true) if at > 0 => _ = lines.remove(at - 1),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "\
# Our shop.
[package]
name = \"shop\"   # not `store`

[dependencies]
# How we say things.
words = { git = \"https://x.org/w\", tag = \"v1\" }  # the old one

[rust] # crates
serde = { version = \"1\", features = [
    \"derive\", # for orders
] }
regex.version = \"1\"
regex.features = [\"std\"]

[rust.tokio]
version = \"1\"

# Fast.
[build]
target-cpu = \"native\"
";

    #[test]
    fn a_line_goes_after_the_last_one_of_its_table() {
        let new = with(MANIFEST, Table::Crates, "log = \"0.4\"");
        assert_eq!(new, MANIFEST.replace("[\"std\"]\n", "[\"std\"]\nlog = \"0.4\"\n"));
        let new = with(MANIFEST, Table::Packages, "shelf = { path = \"../shelf\" }");
        assert_eq!(new, MANIFEST.replace("old one\n", "old one\nshelf = { path = \"../shelf\" }\n"));
    }

    #[test]
    fn a_table_is_made_when_there_is_none() {
        let add = |text: &str| with(text, Table::Crates, "log = \"1\"");
        let new = "[package]\nname = \"a\"\n\n[rust]\nlog = \"1\"\n";
        assert_eq!(add("[package]\nname = \"a\"\n"), new);
        assert_eq!(add("[package]\nname = \"a\"\n\n"), new);
        assert_eq!(add("[package]\nname = \"a\""), new);
        assert_eq!(add("[package]\r\nname = \"a\"\r\n"), new.replace('\n', "\r\n"));
        assert_eq!(add(""), "[rust]\nlog = \"1\"\n");
        assert_eq!(add("[rust]"), "[rust]\nlog = \"1\"\n");
        assert_eq!(add("[rust]\n\n[build]\n"), "[rust]\nlog = \"1\"\n\n[build]\n");
        assert_eq!(add("[rust]\na = \"1\""), "[rust]\na = \"1\"\nlog = \"1\"\n");
    }

    #[test]
    fn an_entry_goes_with_all_its_lines() {
        let gone = |name: &str| without(MANIFEST, Table::Crates, name);
        let list = "serde = { version = \"1\", features = [\n    \"derive\", # for orders\n] }\n";
        assert_eq!(gone("serde"), MANIFEST.replace(list, ""));
        assert_eq!(gone("regex"), MANIFEST.replace("regex.version = \"1\"\nregex.features = [\"std\"]\n", ""));
        assert_eq!(gone("tokio"), MANIFEST.replace("[rust.tokio]\nversion = \"1\"\n\n", ""));
        assert_eq!(gone("version"), MANIFEST);
        assert_eq!(gone("words"), MANIFEST);
        // The comment above stays, and so the table does.
        let words = "words = { git = \"https://x.org/w\", tag = \"v1\" }  # the old one\n";
        assert_eq!(without(MANIFEST, Table::Packages, "words"), MANIFEST.replace(words, ""));
    }

    #[test]
    fn what_was_added_can_be_removed_again() {
        for text in ["[package]\nname = \"a\"\n", "", "[package]\nname = \"a\"\n\n[rust]\nb = \"1\"\n\n[build]\n"] {
            let new = with(text, Table::Packages, "log = { path = \"../log\" }");
            assert_eq!(without(&new, Table::Packages, "log"), text);
        }

        assert_eq!(without("[rust]\na = \"1\"\n\n[build]\n", Table::Crates, "a"), "[build]\n");
    }

    #[test]
    fn a_bracket_in_a_text_opens_nothing() {
        let text = "[rust]\na = { path = \"../[a\" } # [\nb = \"1\"\n";
        assert_eq!(entries(text).iter().map(|e| &*e.name).collect::<Vec<_>>(), ["a", "b"]);
    }
}
