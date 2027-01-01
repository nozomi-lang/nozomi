//! The formatter. There is one way to write each thing, and this knows it.
//!
//! It is a list of small passes over the text ([`PASSES`]). Each one parses
//! what the last one left, finds what it cares about in the tree, and edits
//! the text there. It never changes what a program does, or which lines are
//! nested. Broken code is formatted too, as far as the parser
//! understands it.
//!
//! It knows no types. A name that a file gives to something of its own isn't
//! taken for an old spelling.

mod assert_parens;
mod calls;
mod calls_with_parens;
mod edits;
mod holes;
mod lines;
mod old_spellings;
mod spacing;
mod spelling;
#[cfg(test)]
mod tests;
mod types;
mod view;
mod wrapping;

use crate::layout::{is_header, layout, EventKind};
use crate::lexer::{lex, Keyword, Lexed, Punct, Token, TokenKind, Trivia, TriviaKind};
use crate::tree::NodeKind;
use assert_parens::assert_parens;
use calls::*;
use calls_with_parens::call_parens;
pub use calls_with_parens::{GIVES_ANY, WITHOUT_ARGUMENT, WITH_ARGUMENT};
use edits::*;
use holes::holes;
use lines::*;
use old_spellings::*;
use spacing::*;
use spelling::*;
use types::*;
pub use wrapping::wrapping_operator;

/// Format `source` canonically.
///
/// Owns indentation (two spaces per block level, and in a bracket at the end
/// of a line), the spacing
/// around operators (one space on both sides), the canonical call
/// spellings, match-arm head and or-pattern `|` spacing, comma
/// spacing (no space before, one space after), brackets that touch what
/// is in them, colon spacing
/// and `=` spacing (one space on both sides: binding
/// values, definition bodies, `const` items, type aliases and
/// labelled-parameter defaults), brace spacing (one space
/// around `{`/`}` named-field groups), path and dot spacing
/// (a dot touching what follows, a lower-case chain's
/// left side touching), `in`/`else`/`then` keyword spacing (one space
/// on both sides) and type-arrow `->` spacing (one space on both sides),
/// one space between two tokens of a line, and before a comment at its end
/// unless comments stand below each other, no spaces at the end of a line,
/// statement-`if` line breaking (one line when it fits in 80
/// columns, two otherwise) and blank lines (a run of empty
/// lines collapses to one). The code in a `#{…}` has the same form. Everything else — continuation-line breaks and
/// other spacing inside a line — is left as the author wrote it.
pub fn format(source: &str) -> String {
    format_report(source).0
}

/// The formatter's passes, in order, with the name each rewritten region
/// is reported under: `nozomi check --canonical` reports what is left, with
/// the code `non-canonical`.
const PASSES: &[(&str, fn(&str) -> String)] = &[
    ("iter_removal", iter_removal),
    ("iter_mut_removal", iter_mut_removal),
    ("into_iter_removal", into_iter_removal),
    ("mutable_loops", mutable_loops),
    ("labelled_try_removal", labelled_try_removal),
    ("into_removal", into_removal),
    ("rc_clone_removal", rc_clone_removal),
    ("call_parens", call_parens),
    ("assert_parens", assert_parens),
    ("call_borrow_removal", call_borrow_removal),
    ("box_new_removal", box_new_removal),
    ("atom_paren_removal", atom_paren_removal),
    ("unless_removal", unless_removal),
    ("discard_spelling", discard_spelling),
    ("match_borrow_removal", match_borrow_removal),
    ("closure_canonicalization", closure_canonicalization),
    ("deref_assign_removal", deref_assign_removal),
    ("number_suffixes", number_suffixes),
    ("optional_type_removal", optional_type_removal),
    ("variant_path_removal", variant_path_removal),
    ("path_dots", path_dots),
    ("fail_spelling", fail_spelling),
    ("deriving_spelling", deriving_spelling),
    ("needless_ok", needless_ok),
    ("where_clause_removal", where_clause_removal),
    ("let_in_canonicalization", let_in_canonicalization),
    ("operator_spacing", operator_spacing),
    ("arm_spacing", arm_spacing),
    ("comma_spacing", comma_spacing),
    ("bracket_spacing", bracket_spacing),
    ("colon_spacing", colon_spacing),
    ("equals_spacing", equals_spacing),
    ("use_braces", use_braces),
    ("brace_spacing", brace_spacing),
    ("dot_colon_spacing", dot_colon_spacing),
    ("keyword_spacing", keyword_spacing),
    ("word_spacing", word_spacing),
    ("comment_spacing", comment_spacing),
    ("statement_if_lines", statement_if_lines),
    ("holes", holes),
    ("blank_lines", blank_lines),
    ("indentation", indentation),
];

/// More than any code has needed, so that two passes that undo each other
/// can't go on for ever.
const MAX_ROUNDS: usize = 20;

/// A region the formatter rewrote: the pass that rewrote it, and the byte
/// range it covers in the original source. `start` is the first byte that
/// differs (the report's position points at the rewrite, not at the line's
/// start), `end` the end of the changed region.
#[derive(Debug)]
pub struct CanonicalChange {
    pub pass: &'static str,
    pub start: usize,
    pub end: usize,
}

/// Format `source` and report every rewritten region, in source order,
/// naming the pass that rewrote it. The parser has no symbolic codes and
/// the formatter's edits are whitespace ranges, so one `non-canonical`
/// code naming the pass is the simplest report ("## Canonical Form":
/// `nozomi check --canonical`). Regions from different passes that overlap
/// are merged into one, keeping the first pass's name.
pub fn format_report(source: &str) -> (String, Vec<CanonicalChange>) {
    let mut cur = source.to_string();
    // Every pass's line-diff regions, in that pass's input coordinates, so
    // a later pass's region can be mapped back to the original source.
    let mut steps: Vec<Vec<Region>> = Vec::with_capacity(PASSES.len());
    let mut changes: Vec<(usize, usize, &'static str)> = Vec::new();
    // The number of passes in a row that had nothing to do. A pass can make
    // work for an earlier one, so all of them run until none has any.
    let mut idle = 0;

    for (name, pass) in PASSES.iter().cycle().take(PASSES.len() * MAX_ROUNDS) {
        let next = pass(&cur);

        if next == cur {
            idle += 1;

            if idle == PASSES.len() {
                break;
            }

            continue;
        }

        idle = 0;
        let regions = diff_regions(&cur, &next);

        for &(os, oe, ns, ne) in &regions {
            // The first byte that differs inside the region.
            let prefix = cur[os..oe].bytes().zip(next[ns..ne].bytes()).take_while(|(a, b)| a == b).count();
            // Map the boundary back to the original source through every
            // earlier pass's diff (each maps its input to its output).
            let mut start = os + prefix;
            let mut end = oe;

            for step in steps.iter().rev() {
                start = invert_point(start, step);
                end = invert_point(end, step);
            }

            if end < start {
                end = start;
            }

            changes.push((start, end, name));
        }

        steps.push(regions);
        cur = next;
    }

    changes.sort_by_key(|(start, _, _)| *start);
    let mut merged: Vec<CanonicalChange> = Vec::new();

    for (start, end, pass) in changes {
        if let Some(last) = merged.last_mut() {
            if start <= last.end {
                last.end = last.end.max(end);
                continue;
            }
        }

        merged.push(CanonicalChange { pass, start, end });
    }

    (cur, merged)
}

/// One changed region between two versions of the text: the old byte range
/// `[os, oe)` corresponds to the new byte range `[ns, ne)`.
type Region = (usize, usize, usize, usize);

/// Split the difference between `old` and `new` into changed regions, one
/// per run of differing lines (an LCS on lines). Lines keep their trailing
/// newline (`split_inclusive`), so every region covers whole lines.
fn diff_regions(old: &str, new: &str) -> Vec<Region> {
    let old_lines: Vec<&str> = old.split_inclusive('\n').collect();
    let new_lines: Vec<&str> = new.split_inclusive('\n').collect();
    let n = old_lines.len();
    let m = new_lines.len();
    let mut old_starts = Vec::with_capacity(n + 1);
    let mut acc = 0usize;

    for line in &old_lines {
        old_starts.push(acc);
        acc += line.len();
    }

    old_starts.push(acc);
    let mut new_starts = Vec::with_capacity(m + 1);
    let mut acc = 0usize;

    for line in &new_lines {
        new_starts.push(acc);
        acc += line.len();
    }

    new_starts.push(acc);

    // LCS length table, then a backtrack that pairs equal lines.
    let mut dp = vec![0u32; (n + 1) * (m + 1)];

    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * (m + 1) + j] = if old_lines[i] == new_lines[j] {
                dp[(i + 1) * (m + 1) + j + 1] + 1
            } else {
                dp[(i + 1) * (m + 1) + j].max(dp[i * (m + 1) + j + 1])
            };
        }
    }

    let mut regions = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    let mut open: Option<(usize, usize)> = None;

    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            if let Some((oi, nj)) = open.take() {
                regions.push((old_starts[oi], old_starts[i], new_starts[nj], new_starts[j]));
            }

            i += 1;
            j += 1;
        } else if dp[(i + 1) * (m + 1) + j] >= dp[i * (m + 1) + j + 1] {
            if open.is_none() {
                open = Some((i, j));
            }

            i += 1;
        } else {
            if open.is_none() {
                open = Some((i, j));
            }

            j += 1;
        }
    }

    // Whatever is left is one changed region: a deletion when only old
    // lines remain, an insertion when only new lines remain. The region
    // runs to the end of both texts, so its ends are the last offsets.
    if let Some((oi, nj)) = open {
        regions.push((old_starts[oi], old_starts[n], new_starts[nj], new_starts[m]));
    } else if i < n || j < m {
        regions.push((old_starts[i], old_starts[n], new_starts[j], new_starts[m]));
    }

    regions
}

/// Map an offset in the newer version of a diff back to the older one: a
/// point inside a changed region lands inside the region's old range (the
/// region's bytes are not one-to-one), and a point outside shifts by the
/// region's length delta.
fn invert_point(q: usize, regions: &[Region]) -> usize {
    let mut p = q as isize;

    for &(os, oe, ns, ne) in regions {
        if q < ns {
            return p.max(0) as usize;
        } else if q < ne {
            return (os as isize + (q - ns) as isize).min(oe as isize).max(0) as usize;
        } else {
            // The point is past the region: shift by its length delta, which
            // is negative when the region grew (an insertion).
            p += oe as isize - ne as isize;
        }
    }

    p.max(0) as usize
}
