//! `total // 2`, which is a division in Python, and a comment here.

use super::{Applies, CheckError, Sources};
use crate::ast::Span;
use nozomi_syntax::lexer::{lex, Keyword, Punct, TokenKind};
use std::collections::BTreeSet;

/// Nobody sees such a line any more once the other errors are gone, so it comes before all edits.
pub(super) fn write(errors: &mut Vec<CheckError>, sources: &Sources) {
    let files: BTreeSet<File> = errors.iter().map(|e| file_of(&e.span, sources)).collect();

    for (start, end) in files {
        let divided = divisions(&sources.whole()[start..end]);

        if divided.is_empty() {
            continue;
        }

        let in_file = errors.iter_mut().filter(|e| (start..end).contains(&e.span.start));
        in_file.filter_map(|e| e.fix.as_mut()).for_each(|fix| fix.applies = Applies::Maybe);

        for at in divided {
            let message = "`//` starts a comment, so nothing is divided here";
            let mut error = CheckError::new("syntax", &(start + at..start + at + 2), message);
            error.help = Some("write `/`, which gives a whole number for two whole numbers: -3 for `-7 / 2`".into());
            errors.push(error);
        }
    }
}

/// Where a file starts and ends in the text of them all.
type File = (usize, usize);

fn file_of(span: &Span, sources: &Sources) -> File {
    let (_, text, at) = sources.locate(span);
    let start = span.start - at.start;
    (start, start + text.len())
}

/// Where a line that gives a value back, or to a name without a `let`, ends with a `//` and
/// another value.
fn divisions(text: &str) -> Vec<usize> {
    let lexed = lex(text);
    let comments = lexed.trivia.iter().filter(|t| t.kind.is_comment() && text[t.range.clone()].starts_with("//"));

    let is_division = |at: &usize| {
        let before = lexed.tokens.partition_point(|t| t.range.start < *at);
        let line = text[..*at].rfind('\n').map_or(0, |end| end + 1);
        let first = lexed.tokens.partition_point(|t| t.range.start < line);
        let (Some(last), [one, two, ..]) = (lexed.tokens[..before].last(), &lexed.tokens[first..before]) else {
            return false;
        };

        let is_kept = one.kind == TokenKind::Keyword(Keyword::Return)
            || one.kind == TokenKind::Ident && text[two.range.clone()].ends_with('=');
        let is_value = matches!(last.kind, TokenKind::Ident | TokenKind::Punct(Punct::RParen | Punct::RBracket))
            || text[last.range.clone()].starts_with(|c: char| c.is_ascii_digit());

        let by = text[*at + 2..].lines().next().unwrap_or_default();
        let by = by.split('#').next().unwrap_or_default().trim();
        let is_number = !by.is_empty() && by.bytes().all(|b| b.is_ascii_digit());
        let is_name =
            || lexed.tokens[..before].iter().any(|t| t.kind == TokenKind::Ident && text[t.range.clone()] == *by);

        is_kept && is_value && (is_number || is_name())
    };

    comments.map(|t| t.range.start).filter(is_division).collect()
}
