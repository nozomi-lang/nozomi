//! Colours for errors in a terminal. The text stays the same without them.

use std::io::IsTerminal;

const RED: &str = "1;31";
const YELLOW: &str = "1;33";
const GREEN: &str = "32";
const BLUE: &str = "1;34";
const CYAN: &str = "1;36";
const BOLD: &str = "1";

/// Are errors read by a person? <https://no-color.org> turns colours off.
pub fn wanted() -> bool {
    let off = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    !off && std::env::var_os("TERM").is_none_or(|t| t != "dumb") && std::io::stderr().is_terminal()
}

fn with(code: &str, text: &str) -> String {
    if text.is_empty() {
        String::new()
    } else {
        format!("\x1b[{code}m{text}\x1b[0m")
    }
}

/// An error or a warning as `report.rs` draws it, in colours.
pub fn problem(text: &str) -> String {
    let main = if text.starts_with("warning") { YELLOW } else { RED };
    text.split_inclusive('\n').map(|line| painted(line, main)).collect()
}

/// `ok` or `failed`, for how a command ended.
pub fn result(is_ok: bool) -> String {
    let (word, color) = if is_ok { ("ok", GREEN) } else { ("failed", RED) };
    if wanted() {
        with(color, word)
    } else {
        word.to_string()
    }
}

fn painted(line: &str, main: &str) -> String {
    for level in ["error", "warning"] {
        if let Some((head, message)) = line.strip_prefix(level).and_then(|_| line.split_once(": ")) {
            let message = message.trim_end_matches('\n');
            return format!("{}{}\n", with(main, head), with(BOLD, &format!(": {message}")));
        }
    }

    // The number of the line, then what the rest of it is.
    let edge = line.find(|c: char| c != ' ' && !c.is_ascii_digit()).unwrap_or(line.len());
    let (number, rest) = line.split_at(edge);
    let body = |n: usize| rest[n..].trim_end_matches('\n');

    if rest.starts_with("--> ") {
        return format!("{number}{} {}\n", with(BLUE, "-->"), body(4));
    }

    if rest.starts_with("| ") && number.trim().is_empty() {
        let marks = body(2);
        let color = if marks.trim_start().starts_with('^') { main } else { BLUE };
        return format!("{number}{} {}\n", with(BLUE, "|"), with(color, marks));
    }

    if rest.starts_with('|') {
        return format!("{}{}\n", with(BLUE, &format!("{number}|")), body(1));
    }

    if rest.starts_with("= ") {
        let (word, text) = body(2).split_once(": ").unwrap_or(("", body(2)));
        return match word {
            "help" | "note" => format!("{number}{} {} {text}\n", with(BLUE, "="), with(CYAN, &format!("{word}:"))),
            _ => format!("{number}{} {}\n", with(BLUE, "="), body(2)),
        };
    }

    match rest.chars().next() {
        Some('-') if !number.trim().is_empty() => format!("{}{}\n", with(BLUE, number), with(RED, body(0))),
        Some('+') if !number.trim().is_empty() => format!("{}{}\n", with(BLUE, number), with(GREEN, body(0))),
        _ => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_change_no_text() {
        let text = "error[use-after-move]: `a: b` was moved\n  --> a.nz:12:3\n   |\n9  |   f a\n   |     - it was moved here\n...\n\
                    12 |   a | b\n   |   ^\n   |\n   = help: copy it\n   |\n9  -   f a\n9  +   f a.clone\n   |\n   = run `nozomi explain`\n";
        let shown = problem(text);
        let mut plain = String::new();

        for part in shown.split('\x1b') {
            plain.push_str(part.strip_prefix('[').and_then(|p| p.split_once('m')).map_or(part, |p| p.1));
        }

        assert_eq!(plain, text);
        assert!(shown.starts_with("\x1b[1;31merror[use-after-move]\x1b[0m"));
        assert!(shown.contains("\x1b[1;34m  - it was moved here") || shown.contains("- it was moved here\x1b[0m"));
        assert!(shown.contains("\x1b[32m+   f a.clone\x1b[0m"));
    }
}
