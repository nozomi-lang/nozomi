//! Where each thing of a crate is in its source, and the first paragraph of what its author says
//! about it. Only the editor reads these files: they stand beside those with the types, so that a
//! check has nothing to do with them.

use super::cargo::{find_manifest, kept_std_places};
use super::docs::{id, ids, inner, name, Id};
use super::import::STD;
use super::paragraph::first_paragraph;
use super::rustdoc::Rustdoc;
use crate::json::{parse, quoted, Json};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::fmt::Write;
use std::path::{Path, PathBuf};

/// What `rustdoc` says about an item, apart from its type.
pub struct Note {
    file: String,
    line: usize,
    column: usize,
    docs: String,
    /// The names in the docs that lead to other items.
    links: Vec<String>,
}

impl Note {
    /// Takes it out of an item.
    pub fn of(item: &Json) -> Option<Note> {
        let span = item.has("span")?;
        let [line, column] = span.get("begin")?.items() else { return None };
        let links = match item.get("links") {
            Some(Json::Object(links)) => links.iter().map(|link| link.0.clone()).collect(),
            _ => vec![],
        };
        Some(Note {
            file: span.get("filename")?.str()?.to_string(),
            line: line.usize()?,
            column: column.usize()?,
            docs: item.has("docs").and_then(Json::str).unwrap_or_default().to_string(),
            links,
        })
    }
}

/// A line for each item under the file it is in, and one for each other path that leads to it.
/// `moved` says where a file really is.
pub fn write(docs: &Rustdoc, moved: impl Fn(&str) -> Option<String>) -> String {
    let mut places = Places { docs, lines: vec![], others: vec![] };
    let mut first: HashMap<Id, &str> = HashMap::new();

    for (of, path) in docs.paths() {
        match first.get(&of) {
            Some(first) => places.others.push((path.into(), first.to_string())),
            None => {
                first.insert(of, path);
                places.add(of, path);
            }
        }
    }

    let Places { mut lines, mut others, .. } = places;
    // `pub use clap_builder::*`
    others
        .extend(docs.whole().filter_map(|(module, path)| Some((path.into(), docs.declared(module)?.path.join("::")))));
    lines.sort_by(|a, b| (&a.0.file, a.0.line, &a.1).cmp(&(&b.0.file, b.0.line, &b.1)));
    others.retain(|(path, other)| path != other);
    others.sort();
    others.dedup();

    let (mut out, mut file) = (String::new(), "");

    for (path, other) in &others {
        _ = writeln!(out, "= {path} {other}");
    }

    for (note, path, see) in &lines {
        if note.file != file {
            file = &note.file;
            _ = writeln!(out, "in {}", moved(file).as_deref().unwrap_or(file));
        }

        let about = match see {
            Some(see) => format!("> {see}"),
            None => quoted(&first_paragraph(&note.docs, &note.links)),
        };
        _ = writeln!(out, "{path} {} {} {about}", note.line, note.column);
    }

    out
}

struct Places<'d> {
    docs: &'d Rustdoc,
    /// An item, its path, and the one that has its docs if it has none.
    lines: Vec<(&'d Note, String, Option<String>)>,
    /// A path, and the one that it stands for.
    others: Vec<(String, String)>,
}

impl<'d> Places<'d> {
    fn add(&mut self, of: Id, path: &str) {
        let declared = self.docs.declared(of).map(|d| d.path.join("::")).filter(|declared| declared != path);

        let Some(item) = self.docs.item(of) else {
            // Of another crate.
            self.others.extend(declared.map(|declared| (path.into(), declared)));
            return;
        };

        self.others.extend(declared.map(|declared| (declared, path.into())));
        self.line(of, path.into(), None);
        let (kind, data) = inner(item);

        match kind {
            "struct" | "union" => self.fields(data, path),
            "enum" => {
                for variant in ids(data.get("variants")) {
                    let Some(item) = self.docs.item(variant) else { continue };
                    let path = format!("{path}::{}", name(item));
                    self.fields(inner(item).1, &path);
                    self.line(variant, path, None);
                }
            }
            "trait" => self.items(data, path, None),
            _ => {}
        }

        let mut seen = HashSet::new();

        // Those of the type itself come first: they win over those of a trait.
        for of_trait in [false, true] {
            for imp in ids(data.get("impls")).into_iter().filter_map(|imp| self.docs.item(imp)) {
                let (_, about) = inner(imp);
                let of = about.has("trait").and_then(|t| t.get("id")).and_then(id);
                let is_derived =
                    imp.get("attrs").is_some_and(|all| all.any(&|a| a.str() == Some("automatically_derived")));

                if of.is_some() == of_trait && !is_derived && about.has("blanket_impl").is_none() {
                    let of = of.and_then(|of| self.docs.declared(of)).map(|d| d.path.join("::"));
                    let new = ids(about.get("items")).into_iter().filter(|i| seen.insert(self.docs.item(*i).map(name)));
                    let new: Vec<Id> = new.collect();
                    self.all(new, path, of.as_deref());
                }
            }
        }
    }

    fn items(&mut self, data: &Json, path: &str, of: Option<&str>) {
        self.all(ids(data.get("items")), path, of);
    }
    /// The functions and constants in an `impl` or a trait. `of` is the trait of an `impl`.
    fn all(&mut self, items: Vec<Id>, path: &str, of: Option<&str>) {
        for id in items {
            let Some(item) = self.docs.item(id).filter(|item| inner(item).0 != "assoc_type") else {
                continue;
            };
            let name = name(item);
            self.line(id, format!("{path}::{name}"), of.map(|of| format!("{of}::{name}")));
        }
    }
    /// `Order.total`, since a method can have the same name.
    fn fields(&mut self, data: &Json, path: &str) {
        let Some(kind) = data.get("kind") else { return };
        let fields = kind.get("plain").or(kind.get("struct")).and_then(|s| s.get("fields"));

        for field in ids(fields) {
            if let Some(item) = self.docs.item(field) {
                self.line(field, format!("{path}.{}", name(item)), None);
            }
        }
    }

    fn line(&mut self, of: Id, path: String, see: Option<String>) {
        if let Some(note) = self.docs.note(of) {
            self.lines.push((note, path, see.filter(|_| note.docs.is_empty())));
        }
    }
}

/// Where the source of something is, and what it says about it.
#[derive(Debug, PartialEq)]
pub struct Place {
    pub file: PathBuf,
    /// The first one is 1, in characters, as `rustc` counts.
    pub line: usize,
    pub column: usize,
    pub about: String,
}

/// The place of `regex::Regex::new`, or of `orders::Order.total`, for a program at `program`.
pub fn place_of(program: &Path, path: &str) -> Option<Place> {
    let folder = find_manifest(program).map(|manifest| manifest.with_file_name("target/nozomi/docs"));
    let text_of = |krate: &str| {
        let file = match STD.contains(&krate) {
            true => kept_std_places(krate)?,
            false => folder.as_ref()?.join(format!("{krate}.{PLACES}")),
        };
        super::kept::read(&file, "")
    };
    look_up(path, &text_of, MOST_STEPS)
}

/// What the name of such a file ends with.
pub const PLACES: &str = "places";

/// One crate shows what another one has, and that one what a third one has.
const MOST_STEPS: usize = 8;

fn look_up(path: &str, text_of: &dyn Fn(&str) -> Option<String>, steps: usize) -> Option<Place> {
    let text = text_of(path.split("::").next()?)?;

    if let Some((mut place, see)) = find(&text, path) {
        let there = see.filter(|_| steps > 0).and_then(|see| look_up(see, text_of, steps - 1));
        place.about = there.map_or(place.about, |there| there.about);
        return Some(place);
    }

    let others = if steps > 0 { elsewhere(&text, path) } else { vec![] };
    others.iter().find_map(|path| look_up(path, text_of, steps - 1))
}

/// The line of this path, and the path that has its docs if that is another one.
fn find<'t>(text: &'t str, path: &str) -> Option<(Place, Option<&'t str>)> {
    let mut file = "";

    for line in text.lines() {
        if let Some(next) = line.strip_prefix("in ") {
            file = next;
        } else if let Some(rest) = line.strip_prefix(path).and_then(|rest| rest.strip_prefix(' ')) {
            let mut words = rest.splitn(3, ' ');
            let mut number = || words.next()?.parse().ok();
            let (line, column) = (number()?, number()?);
            let said = words.next()?;
            let see = said.strip_prefix("> ");
            let about = if see.is_some() { String::new() } else { parse(said)?.str()?.to_string() };
            return Some((Place { file: file.into(), line, column, about }, see));
        }
    }

    None
}

/// The other paths that stand for this one, or for what it is in, the nearest first.
fn elsewhere(text: &str, path: &str) -> Vec<String> {
    let others = text.lines().map_while(|line| line.strip_prefix("= ")?.split_once(' '));
    let fits = |known: &str| path.strip_prefix(known).filter(|rest| rest.is_empty() || rest.starts_with([':', '.']));
    let mut fitting: Vec<_> = others.filter_map(|(known, other)| Some((fits(known)?, other))).collect();
    fitting.sort_by_key(|(rest, _)| rest.len());
    fitting.into_iter().map(|(rest, other)| format!("{other}{rest}")).collect()
}
