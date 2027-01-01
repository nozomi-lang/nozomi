//! How usual the names of the language and its library are, for the order of a completion.
//!
//! `usual_names.txt` says how often each of them stands in `examples`, `comparisons` and `std`, the
//! most usual first. What comes after a dot is written with it. This counts them anew:
//!
//! ```text
//! cargo test -p nozomi --bin nozomi count_the_names -- --ignored
//! ```

use nozomi_syntax::table::{HashMap, New};
use std::sync::LazyLock;

static PLACES: LazyLock<HashMap<&str, usize>> = LazyLock::new(|| {
    let mut places = HashMap::new();
    places.extend(
        include_str!("usual_names.txt")
            .lines()
            .enumerate()
            .filter_map(|(place, line)| Some((line.split_once(' ')?.0, place))),
    );
    places
});

/// The place of a name among the others. One that is seldom used comes after all of them.
pub fn place(name: &str, is_member: bool) -> usize {
    let found = if is_member { PLACES.get(&format!(".{name}")[..]) } else { PLACES.get(name) };
    found.copied().unwrap_or(PLACES.len())
}

#[cfg(test)]
mod tests {
    use crate::lsp::completion::{BUILT_IN_TYPES, KEYWORDS};
    use nozomi_compiler::builtins::PRELUDE;
    use nozomi_compiler::check::builtin_members;
    use nozomi_compiler::link::{library_methods, library_names};
    use nozomi_syntax::lexer::{lex, TokenKind};
    use std::collections::{BTreeSet, HashMap};
    use std::path::{Path, PathBuf};

    /// Seldom enough to come by the alphabet.
    const LEAST: usize = 3;

    fn programs(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();

            if path.is_dir() {
                programs(&path, found);
            } else if path.extension().is_some_and(|e| e == "nz") {
                found.push(path);
            }
        }
    }

    /// The names that the library declares in these lines.
    fn declared(text: &str) -> impl Iterator<Item = String> + '_ {
        let head =
            |line: &'_ str| line.trim_start().strip_prefix("val ").or(line.strip_prefix("  let ")).map(String::from);
        text.lines().filter_map(head).filter_map(|rest| Some(rest.split([' ', '<', ':']).next()?.to_string()))
    }

    #[test]
    #[ignore = "it writes `usual_names.txt`"]
    fn count_the_names() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        ["examples", "comparisons", "std"].iter().for_each(|folder| programs(&root.join(folder), &mut files));

        let mut members = BTreeSet::new();
        let mut words: BTreeSet<&str> = KEYWORDS.iter().chain(BUILT_IN_TYPES).copied().collect();
        words.extend(
            PRELUDE.iter().map(|p| p.0).chain(library_names().map(|n| n.0)).chain(["Some", "None", "Ok", "Err"]),
        );

        for of in BUILT_IN_TYPES {
            let built_in = builtin_members(of, false).chain(builtin_members(of, true));
            members.extend(built_in.map(|m| m.0.to_string()));
            members.extend(declared(library_methods(of).unwrap_or("")));
        }

        let mut counts: HashMap<String, usize> = HashMap::new();

        for path in &files {
            let text = std::fs::read_to_string(path).unwrap();

            if path.starts_with(root.join("std")) {
                members.extend(declared(&text));
            }

            let tokens = lex(&text).tokens;

            for (i, token) in tokens.iter().enumerate() {
                if matches!(token.kind, TokenKind::Ident | TokenKind::Keyword(_)) {
                    let is_member = i > 0 && &text[tokens[i - 1].range.clone()] == ".";
                    let name = &text[token.range.clone()];
                    *counts.entry(if is_member { format!(".{name}") } else { name.into() }).or_default() += 1;
                }
            }
        }

        let is_known = |name: &str| name.strip_prefix('.').map_or(words.contains(name), |name| members.contains(name));
        let mut usual: Vec<_> = counts.into_iter().filter(|(name, n)| *n >= LEAST && is_known(name)).collect();
        usual.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let list: String = usual.iter().map(|(name, n)| format!("{name} {n}\n")).collect();
        std::fs::write(root.join("crates/nozomi/src/lsp/usual_names.txt"), list).unwrap();
    }
}
