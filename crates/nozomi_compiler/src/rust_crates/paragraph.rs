//! The first paragraph of the docs in a crate, for an editor.

/// A longer example in Rust says little to somebody who writes Nozomi.
const LONG: usize = 5;

/// `links` are the names in the docs that lead to other items. An editor can't follow those.
pub fn first_paragraph(docs: &str, links: &[String]) -> String {
    let mut lines = docs.lines();
    let mut out: Vec<&str> = Vec::new();

    while let Some(line) = lines.next() {
        let start = line.trim_start();

        if let Some(language) = start.strip_prefix("```").or(start.strip_prefix("~~~")) {
            let fence = &start[..3];
            let code: Vec<&str> = lines.by_ref().take_while(|line| !line.trim_start().starts_with(fence)).collect();
            out.extend(example(language, &code));
        } else if start.is_empty() {
            if !out.is_empty() {
                break;
            }
        } else if !is_for_a_page(start) {
            out.push(line.trim_end());
        }
    }

    without_links(&out.join("\n"), docs, links)
}

/// A title, or a picture with a link, as many crates start with.
fn is_for_a_page(line: &str) -> bool {
    let is_title = line.trim_start_matches('#').starts_with(' ') && line.starts_with('#');
    is_title || ["[![", "![", "<"].iter().any(|sign| line.starts_with(sign))
}

fn example<'d>(language: &str, code: &[&'d str]) -> Vec<&'d str> {
    const RUST: [&str; 6] = ["rust", "no_run", "ignore", "should_panic", "compile_fail", "standalone_crate"];
    let mut words = language.split([',', ' ']).map(str::trim).filter(|word| !word.is_empty());
    let is_rust = words.all(|word| RUST.contains(&word) || word.starts_with("edition") || word.starts_with("ignore-"));

    if !is_rust {
        return [&["```"], code, &["```"]].concat();
    }

    // These only make the example run.
    let is_shown = |line: &&&str| !(line.trim() == "#" || line.trim_start().starts_with("# "));
    let code: Vec<&str> = code.iter().filter(is_shown).copied().collect();

    if code.len() > LONG {
        vec![]
    } else {
        [&["```rust"], &code[..], &["```"]].concat()
    }
}

/// Leaves only the text of each link that leads to no web page: `[text](Regex::new)`.
fn without_links(text: &str, docs: &str, links: &[String]) -> String {
    let (mut out, mut rest) = (String::new(), text);

    while let Some(at) = rest.find(['[', '`']) {
        out += &rest[..at];
        rest = &rest[at..];

        if rest.starts_with('`') {
            let ticks = &rest[..rest.len() - rest.trim_start_matches('`').len()];
            let end = rest[ticks.len()..].find(ticks).map_or(rest.len(), |end| end + 2 * ticks.len());
            out += &rest[..end];
            rest = &rest[end..];
            continue;
        }

        let Some(end) = closing(rest, ['[', ']']) else { break };
        let (inside, after) = (&rest[1..end], &rest[end + 1..]);
        let named = |name: &str| target(docs, name).unwrap_or(name).to_string();

        let (leads_to, behind) = if let (true, Some(end)) = (after.starts_with('('), closing(after, ['(', ')'])) {
            (Some(after[1..end].to_string()), &after[end + 1..])
        } else if let (true, Some(end)) = (after.starts_with('['), closing(after, ['[', ']'])) {
            let name = if end == 1 { inside } else { &after[1..end] };
            (Some(named(name)), &after[end + 1..])
        } else if links.iter().any(|link| link == inside) || target(docs, inside).is_some() {
            (Some(named(inside)), after)
        } else {
            (None, after)
        };

        let inner = || without_links(inside, docs, links);

        out += &match leads_to {
            Some(page) if page.starts_with("http") => format!("[{}]({page})", inner()),
            Some(_) => inner(),
            // `[0, 1]`
            None => format!("[{inside}]"),
        };
        rest = behind;
    }

    out + rest
}

/// The bracket that ends the one at the start.
fn closing(text: &str, [open, close]: [char; 2]) -> Option<usize> {
    let mut depth = 0;

    for (at, c) in text.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;

            if depth == 0 {
                return Some(at);
            }
        }
    }

    None
}

/// Where a line such as `[name]: https://…` leads.
fn target<'d>(docs: &'d str, name: &str) -> Option<&'d str> {
    let mut lines = docs.lines().filter_map(|line| line.trim_start().strip_prefix('['));
    lines.find_map(|line| line.strip_prefix(name)?.strip_prefix("]:")).map(str::trim)
}

#[test]
fn only_the_first_paragraph_is_shown() {
    let shown = |docs: &str| first_paragraph(docs, &["`Regex::new`".to_string(), "Match".to_string()]);

    for (docs, paragraph) in [
        ("", ""),
        ("Finds all.\nAlso none.\n\nMore.", "Finds all.\nAlso none."),
        ("# Tea\n\n[![ci](a.svg)](b)\n\nMakes tea.\n\n# Examples", "Makes tea."),
        (
            "See [`Regex::new`], [Match] and [the book](https://a.b/c).",
            "See `Regex::new`, Match and [the book](https://a.b/c).",
        ),
        (
            "A [text](Regex::find) or [it][here], [0, 1] and `[u8; 4]`.\n\n[here]: https://a.b",
            "A text or [it](https://a.b), [0, 1] and `[u8; 4]`.",
        ),
        ("A [short] [one][].\n\n[short]: struct.Short.html\n[one]: fn.one.html", "A short one."),
        ("Adds:\n```\n# use a::b;\nadd(1);\n```\nMore.\n\nLast.", "Adds:\n```rust\nadd(1);\n```\nMore."),
        ("```\na\nb\nc\nd\ne\nf\n```\n\nOnly this.", "Only this."),
        ("Like\n```text\na\nb\nc\nd\ne\nf\n```", "Like\n```\na\nb\nc\nd\ne\nf\n```"),
        ("Is open [here", "Is open [here"),
        ("An `open [tick", "An `open [tick"),
    ] {
        assert_eq!(shown(docs), paragraph, "{docs}");
    }
}
