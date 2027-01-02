//! Where a problem is after an edit, if the edit can't have to do with it.

use crate::lsp::position::LspRange;
use nozomi_compiler::json::Json;
use std::ops::Range;

pub struct Edit {
    /// From the first line that was changed to the end of its function or type.
    touched: Range<usize>,
    /// So many lines the rest goes down.
    moved: isize,
}

impl Edit {
    pub fn new(before: &str, after: &str) -> Self {
        // Spaces at the end of a line say nothing.
        let [old, new] = [before, after].map(|text| text.lines().map(str::trim_end).collect::<Vec<_>>());
        let first = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let most = old.len().min(new.len()) - first;
        let end = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
        let last = old.len() - end;

        let is_blank = old[first..last].iter().chain(&new[first..new.len() - end]).all(|line| line.is_empty());
        let is_item = |line: &&str| line.starts_with(|c: char| !c.is_whitespace() && !")]}|".contains(c));
        let next = old[last..].iter().position(is_item).map_or(usize::MAX, |more| last + more);
        let touched = if is_blank { last..last } else { first..next };

        Edit { touched, moved: new.len() as isize - old.len() as isize }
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
        // What is above a new line doesn't change.
        assert_eq!(after(&text.replace('1', "1\n  12")), [Some(0), Some(1), None, None, Some(5), Some(6)]);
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
