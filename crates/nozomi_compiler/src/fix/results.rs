//! A function without a type for its result gets one.

use super::{Applies, Fix};
use crate::annotate::header_end;
use crate::ast::{FnDef, Span};
use crate::check::CheckError;
use crate::link::Names;

/// Before the type that the function here gives.
const GIVES: &str = "(->)";

impl Fix {
    /// ` : Vector<&Tree>` before the `=` of this function.
    pub fn result_type(def: &FnDef, ty: &str) -> Option<Fix> {
        let header = def.span.start..def.body.span.start;
        Fix::replace(Applies::Machine, header, format!("{GIVES}{ty}")).filter(|_| def.ret.is_none())
    }

    /// Without this type, the function gives values of its own.
    pub(super) fn writes_result(&self) -> bool {
        self.edits.iter().any(|e| e.new.starts_with(" : "))
    }
}

pub(super) fn write(errors: &mut [CheckError], text: &str, names: &Names) {
    for error in errors {
        let Some((_, fix)) = &error.better else { continue };
        let Some(ty) = fix.edits[0].new.strip_prefix(GIVES) else { continue };
        let header = &fix.edits[0].span;
        let new = format!(" : {}", with_short_names(ty, header, names));
        let fix = header_end(text, header.start, header.end).and_then(|end| Fix::insert(Applies::Machine, end, new));
        error.better = error.better.take().and_then(|(help, _)| Some((help, fix?)));
    }
}

/// The names that the file at `at` has for the types in `ty`.
fn with_short_names(ty: &str, at: &Span, names: &Names) -> String {
    let is_in_name = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let mut out = String::new();
    let mut rest = ty;

    while !rest.is_empty() {
        let (name, after) = rest.split_at(rest.find(|c| !is_in_name(c)).unwrap_or(rest.len()));
        let sign = after.chars().next().map_or(0, char::len_utf8);
        out += &names.of(at, name).unwrap_or(name.to_string());
        out += &after[..sign];
        rest = &after[sign..];
    }

    out
}
