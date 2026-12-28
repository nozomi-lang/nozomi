//! The library as data, for the pages that describe it: all that `std/*.nzi` and
//! `std/types/*.nzi` say. `nozomi fmt` writes one item per line there.

use crate::{fields, object, text};
use nozomi_compiler::check::{FLOATS, INTS};
use nozomi_compiler::json::Json;
use nozomi_compiler::link::{library as modules, LibraryModule};

struct Item {
    kind: &'static str,
    name: String,
    signature: String,
    doc: String,
    line: usize,
    items: Vec<Item>,
}

impl Item {
    fn json(&self) -> Json {
        fields([
            ("kind", text(self.kind)),
            ("name", text(&self.name)),
            ("signature", text(&self.signature)),
            ("doc", text(&self.doc)),
            ("line", Json::Int(self.line as i64)),
            ("changes_self", Json::Bool(self.signature.contains(" : &mut self"))),
            ("items", Json::Array(self.items.iter().map(Item::json).collect())),
        ])
    }
}

/// `{"modules": [{"name": "Fs", "path": "std/fs.nzi", "needs_use": false, "doc": "…", "items": […]}]}`
pub fn library() -> String {
    object([("modules", Json::Array(modules().iter().map(module).collect()))])
}

fn module(module: &LibraryModule) -> Json {
    let (mut doc, items) = read(module);

    if doc.is_empty() {
        let main = items.iter().find(|i| i.name == module.name);
        doc = main.map(|i| i.doc.clone()).unwrap_or_default();
    }

    fields([
        ("name", text(module.name)),
        ("path", text(&module.path)),
        ("needs_use", Json::Bool(module.needs_use)),
        ("doc", text(&doc)),
        ("items", Json::Array(items.iter().map(Item::json).collect())),
    ])
}

/// What a comment at the start says about the module, and its items.
fn read(module: &LibraryModule) -> (String, Vec<Item>) {
    let (mut about, mut items): (Option<String>, Vec<Item>) = (None, Vec::new());
    let mut doc: Vec<&str> = Vec::new();
    // The type that the lines with an indentation belong to.
    let mut of = None;

    for (number, line) in module.interface.lines().enumerate() {
        let code = line.trim();

        if let Some(comment) = code.strip_prefix("///") {
            doc.push(comment.strip_prefix(' ').unwrap_or(comment));
            continue;
        }

        let doc = std::mem::take(&mut doc).join("\n");

        if code.is_empty() {
            about.get_or_insert(doc);
            continue;
        }

        about.get_or_insert_default();

        // Only the library itself can call it.
        if code.starts_with("package val ") {
            continue;
        }

        if let Some(name) = implemented(code) {
            of = items.iter().position(|i| i.kind == "type" && i.name == name);
            continue;
        }

        let is_inside = line.starts_with(' ');
        let (kind, name) = kind(code, is_inside);
        let signature = code.strip_prefix("| ").unwrap_or(code).to_string();
        let item = Item { kind, name: name.to_string(), signature, doc, line: number + 1, items: Vec::new() };

        match of.filter(|_| is_inside) {
            Some(of) => items[of].items.push(item),
            None => {
                of = Some(items.len());
                items.push(item);
            }
        }
    }

    if module.path.starts_with("std/types/") {
        items.iter_mut().for_each(write_built_in);
    }

    (about.unwrap_or_default(), items)
}

/// The name that `text` starts with: `Entry` in `Entry deriving Clone`.
fn word(text: &str) -> &str {
    let text = text.trim_start();
    text.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default()
}

/// The type of an `impl`: `Block` in `impl<T: Clone> Block<T>`.
fn implemented(code: &str) -> Option<&str> {
    let mut rest = code.strip_prefix("impl").filter(|r| r.starts_with([' ', '<']))?;

    if rest.starts_with('<') {
        let mut depth = 0;
        let end = rest.find(|c| {
            depth += (c == '<') as i32 - (c == '>') as i32;
            depth == 0
        })?;
        rest = &rest[end + 1..];
    }

    rest.rsplit(" for ").next().map(word)
}

fn kind(code: &str, is_inside: bool) -> (&'static str, &str) {
    if let Some(variant) = code.strip_prefix("| ") {
        return ("variant", word(variant));
    }

    let start = ["unsafe ", "ignorable "].iter().find_map(|word| code.strip_prefix(word)).unwrap_or(code);

    if let Some(value) = start.strip_prefix("val ") {
        let name = word(value);
        let is_constant = name.chars().all(|c| c.is_ascii_uppercase());
        let kind = if is_inside { "method" } else { "function" };
        return (if is_constant { "constant" } else { kind }, name);
    }

    match start.split_once(' ') {
        Some(("trait", trait_)) => ("trait", word(trait_)),
        Some(("struct" | "enum" | "type", type_)) => ("type", word(type_)),
        _ => ("field", word(start)),
    }
}

/// The compiler has these types without a `struct`, and some lines stand for more
/// than one of them.
fn write_built_in(item: &mut Item) {
    if let ("type", Some(name)) = (item.kind, item.signature.strip_prefix("struct ")) {
        item.signature = match name {
            "Integer" => INTS.join(", "),
            "Float" => FLOATS.join(", "),
            "Lanes" => "i32x4, f32x8, …".to_string(),
            "Mask" => "boolx4, boolx8, …".to_string(),
            "MutPtr<T>" => "*mut T".to_string(),
            "ConstPtr<T>" => "*const T".to_string(),
            name => name.to_string(),
        };
    }
}

#[test]
fn an_impl_says_its_type() {
    assert_eq!(implemented("impl Block<T>"), Some("Block"));
    assert_eq!(implemented("impl<T: Clone> Block<T>"), Some("Block"));
    assert_eq!(implemented("impl<K: Into<Text>, V> Show for Map<K, V>"), Some("Map"));
    assert_eq!(implemented("implicit: bool"), None);
}
