//! Where a problem is after an edit, if the edit can't have to do with it.

use crate::lsp::position::LspRange;
use nozomi_compiler::json::Json;
use std::ops::Range;

/// The places in the old and in the new text that an edit has changed.
pub fn changed(before: &str, after: &str) -> (Range<usize>, Range<usize>) {
    let same = |a: (char, char)| (a.0 == a.1).then_some(a.0.len_utf8());
    let start: usize = before.chars().zip(after.chars()).map_while(same).sum();
    let (old, new) = (&before[start..], &after[start..]);
    let end: usize = old.chars().rev().zip(new.chars().rev()).map_while(same).sum();
    (start..before.len() - end, start..after.len() - end)
}

pub struct Edit {
    /// From the first line that was changed to the end of its function or type.
    touched: Range<usize>,
    /// So many lines the rest goes down.
    moved: isize,
}

impl Edit {
    pub fn new(before: &str, after: &str) -> Self {
        let (old, new) = changed(before, after);
        let lines = |text: &str| text.matches('\n').count();
        let (start, rest) = (old.start, &after[new.end..]);
        let (old, new) = (&before[old], &after[new]);
        let first = lines(&before[..start]);
        let last = first + lines(old);

        let is_blank = old.trim().is_empty() && new.trim().is_empty();
        let ends_line = rest.trim_start_matches([' ', '\t', '\r']).chars().next().is_none_or(|c| c == '\n');
        let is_whole = |text: &str| text.is_empty() || text.ends_with('\n');

        let touched = if is_blank && ends_line {
            last + 1..last + 1
        } else if is_blank && [&before[..start], old, new].into_iter().all(is_whole) {
            last..last
        } else {
            let is_item = |line: &str| line.starts_with(|c: char| !c.is_whitespace() && !")]}|".contains(c));
            let next = before.lines().enumerate().skip(last + 1).find(|(_, line)| is_item(line));
            first..next.map_or(usize::MAX, |(at, _)| at)
        };

        Edit { touched, moved: lines(new) as isize - lines(old) as isize }
    }

    /// Moves a problem with the text of the file `edited`. `false` if the edit can take it away.
    pub fn keeps(&self, problem: &mut Json, is_here: bool, edited: &str) -> bool {
        let Json::Object(parts) = problem else { return false };

        parts.iter_mut().all(|(name, part)| match (name.as_str(), part) {
            ("range", range) => !is_here || self.moves(range),
            ("relatedInformation", Json::Array(all)) => all.iter_mut().all(|one| {
                let Json::Object(one) = one else { return false };
                let Some((_, Json::Object(at))) = one.iter_mut().find(|(name, _)| name == "location") else {
                    return false;
                };
                let is_there = at.iter().any(|(name, uri)| name == "uri" && uri.str() == Some(edited));
                let range = at.iter_mut().find(|(name, _)| name == "range");
                !is_there || range.is_some_and(|(_, range)| self.moves(range))
            }),
            _ => true,
        })
    }

    fn moves(&self, range: &mut Json) -> bool {
        let Some(mut at) = LspRange::from_json(range) else { return false };

        if at.start.line >= self.touched.end {
            at.start.line = at.start.line.saturating_add_signed(self.moved);
            at.end.line = at.end.line.saturating_add_signed(self.moved);
            *range = at.to_json();
            return true;
        }

        at.end.line < self.touched.start
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp::position::Position;

    #[test]
    fn only_what_an_edit_can_change_goes() {
        let text = "let a () =\n  1\n  2\n\nlet b () =\n  3\n";

        // Each line of the old text, and where it is then.
        let after = |new: &str| -> Vec<Option<usize>> {
            let edit = Edit::new(text, new);
            let moved = |line: usize| {
                let at = Position { line, character: 2 };
                let range = LspRange { start: at, end: at }.to_json();
                let mut problem = Json::Object(vec![("range".into(), range)]);
                let stays = edit.keeps(&mut problem, true, "");
                stays.then(|| LspRange::from_json(problem.get("range").unwrap()).unwrap().start.line)
            };
            (0..6).map(moved).collect()
        };

        assert_eq!(after(&text.replace('1', "12")), [Some(0), None, None, None, Some(4), Some(5)]);
        assert_eq!(after(&text.replace('1', "1\n  12")), [Some(0), None, None, None, Some(5), Some(6)]);
        assert_eq!(after(&text.replace("  2\n", "")), [Some(0), Some(1), None, None, Some(3), Some(4)]);
        assert_eq!(after(&text.replace("\n\n", "\nl\n")), [Some(0), Some(1), Some(2), None, Some(4), Some(5)]);
        // Nothing but a place for a new line.
        assert_eq!(after(&text.replace("1\n", "1\n  \n")), [0, 1, 3, 4, 5, 6].map(Some));
        assert_eq!(after(&text.replace("  1\n", "\n  1\n")), [0, 2, 3, 4, 5, 6].map(Some));
        assert_eq!(after(&format!("{text}\n")), [0, 1, 2, 3, 4, 5].map(Some));
        // That one puts the line into another block.
        assert_eq!(after(&text.replace("  2", "    2")), [Some(0), Some(1), None, None, Some(4), Some(5)]);
    }
}
