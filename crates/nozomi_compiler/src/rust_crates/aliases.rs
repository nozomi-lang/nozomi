//! What a crate writes for another name of one of its types: `impl Display for Table` in
//! `toml`, where `Table` is a `Map<String, Value>`. `rustdoc` leaves that out of its JSON, so
//! `rustc` has to say whether it is there.

use super::docs::{ids, inner, Docs, Id, MAX_DEPTH};
use crate::json::{parse, parse_nested, Json};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// The traits that `rustc` is asked about. The error of a `parse` is shown as a text.
const TRAITS: [(&str, &str); 2] =
    [("Display", "std::fmt::Display"), ("FromStr", "std::str::FromStr<Err: std::fmt::Display>")];

struct Question {
    alias: Id,
    of: Id,
    path: String,
    short: &'static str,
    full: &'static str,
}

impl Question {
    fn line(&self) -> String {
        format!("const _: fn() = {{ fn has<T: {}>() {{}} has::<{}> }};", self.full, self.path)
    }
}

/// The names without parameters for a type of the crate that doesn't have the trait at all,
/// as far as `rustdoc` knows.
fn questions(docs: &Docs) -> Vec<Question> {
    let mut found = Vec::new();

    for (alias, of) in docs.aliases() {
        let Some(path) = docs.public(alias) else { continue };
        let about = docs.item(alias).map(|i| inner(i).1);
        let params = about.and_then(|a| a.get("generics")?.get("params")).map(Json::items).unwrap_or_default();
        let is_type = matches!(docs.kind(of), "struct" | "enum" | "union");

        if !params.is_empty() || !is_type {
            continue;
        }

        let impls = ids(docs.item(of).and_then(|t| inner(t).1.get("impls")));
        let known: Vec<&str> = impls.iter().filter_map(|i| written_trait(docs.item(*i)?)).collect();
        let missing = TRAITS.iter().filter(|(short, _)| !known.contains(short));
        found.extend(missing.map(|&(short, full)| Question { alias, of, path: path.into(), short, full }));
    }

    found.sort_by(|a, b| (&a.path, a.short).cmp(&(&b.path, b.short)));
    found
}

/// The last name of the trait of an `impl`, unless it is one for every type.
fn written_trait(imp: &Json) -> Option<&str> {
    let data = inner(imp).1;

    if data.has("blanket_impl").is_some() {
        return None;
    }

    data.has("trait")?.get("path")?.str()?.rsplit("::").next()
}

/// `text` is the JSON of the crate `name`, and `rustc` knows where the crate is.
pub fn with_aliases(name: &str, text: String, rustc: &dyn Fn() -> Command, work: &Path) -> String {
    let Some(docs) = Docs::read(name, &text, &|_| None) else { return text };
    let mut open = questions(&docs);

    // A name that `rustc` can't find hides the other mistakes.
    while !open.is_empty() {
        let Some((wrong, missing)) = mistakes(&open, rustc, work) else { return text };
        let is_done = wrong.is_empty();
        let out = if is_done { missing } else { wrong };
        let mut line = 0;
        open.retain(|_| {
            line += 1;
            !out.contains(&line)
        });

        if is_done {
            break;
        }
    }

    if open.is_empty() {
        return text;
    }

    add(&docs, &open, &text).unwrap_or(text)
}

/// The lines that `rustc` doesn't understand, and those with a type that doesn't have the trait.
fn mistakes(open: &[Question], rustc: &dyn Fn() -> Command, work: &Path) -> Option<(BTreeSet<usize>, BTreeSet<usize>)> {
    let file = work.join("aliases.rs");
    let lines: Vec<String> = open.iter().map(Question::line).collect();
    std::fs::write(&file, lines.join("\n")).ok()?;
    let mut rustc = rustc();
    rustc.args(["--edition=2024", "--error-format=json", "--crate-type=lib", "--crate-name=aliases"]);
    let out = rustc.args(["--emit=metadata", "--cap-lints=allow", "--out-dir"]).arg(work).arg(&file).output().ok()?;
    let (mut wrong, mut missing) = (BTreeSet::new(), BTreeSet::new());

    for message in String::from_utf8_lossy(&out.stderr).lines().filter_map(parse) {
        let code = message.has("code").and_then(|c| c.get("code")).and_then(Json::str);
        let spans = message.get("spans").map(Json::items).unwrap_or_default();
        let main = spans.iter().find(|s| s.get("is_primary").is_some_and(Json::is_true));
        let line = main.and_then(|s| s.get("line_start")).and_then(Json::usize).filter(|l| *l <= open.len());

        match (code, line) {
            // The type doesn't have the trait.
            (Some("E0277"), Some(line)) => missing.insert(line),
            (Some(_), Some(line)) => wrong.insert(line),
            // The crate itself can't be used, so nothing is known.
            (Some(_), None) => return None,
            // How many mistakes there were.
            (None, _) => continue,
        };
    }

    let is_known = out.status.success() || !wrong.is_empty() || !missing.is_empty();
    is_known.then_some((wrong, missing))
}

/// The JSON with an `impl` for each answer, as `rustdoc` writes it, but with nothing in it.
fn add(docs: &Docs, found: &[Question], text: &str) -> Option<String> {
    let mut all = parse_nested(text, MAX_DEPTH)?;
    let index = all.at_mut(&["index"])?;
    let Json::Object(items) = &*index else { return None };
    let last = items.iter().filter_map(|(id, _)| id.parse::<i64>().ok()).max()?;

    for (question, number) in found.iter().zip(last + 1..) {
        let of = inner(docs.item(question.alias)?).1.get("type")?;
        let mut shown = String::new();
        of.write(&mut shown);
        let short = question.short;
        let imp = format!(
            r#"{{"name": null, "attrs": [], "inner": {{"impl": {{
                "generics": {{"params": [], "where_predicates": []}}, "items": [], "provided_trait_methods": [],
                "trait": {{"path": "{short}", "args": null}}, "for": {shown}}}}}}}"#
        );
        let Json::Object(items) = &mut *index else { return None };
        items.push((number.to_string(), parse_nested(&imp, MAX_DEPTH)?));
        let of = index.at_mut(&[&question.of.to_string(), "inner"])?.only_mut()?;

        if let Some(Json::Array(impls)) = of.at_mut(&["impls"]) {
            impls.push(Json::Int(number));
        }
    }

    let mut out = String::new();
    all.write(&mut out);
    Some(out)
}
