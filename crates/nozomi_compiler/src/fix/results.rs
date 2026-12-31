//! A function without a type for its result gets one.

use super::{Applies, Fix};
use crate::annotate::header_end;
use crate::ast::FnDef;
use crate::check::CheckError;

/// Before the type that the function here gives.
const GIVES: &str = "(->)";

impl Fix {
    /// ` : Vector<&Tree>` before the `=` of this function.
    pub fn result_type(def: &FnDef, ty: &str) -> Option<Fix> {
        let header = def.span.start..def.body.span.start;
        Fix::replace(Applies::Machine, header, format!("{GIVES}{ty}")).filter(|_| def.ret.is_none())
    }
}

pub(super) fn write(errors: &mut [CheckError], text: &str) {
    for error in errors {
        let Some(edit) = error.fix.as_ref().map(|f| &f.edits[0]) else { continue };
        let Some(ty) = edit.new.strip_prefix(GIVES) else { continue };

        error.fix = header_end(text, edit.span.start, edit.span.end)
            .and_then(|end| Fix::insert(Applies::Machine, end, format!(" : {ty}")));
    }
}
