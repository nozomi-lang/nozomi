//! What a value of each type looks like while the engine runs, and what showing, comparing and
//! cloning it have to know: a value itself has no type.

use super::steps::Width;
use crate::link::Collection;

/// The number of a form in `Code::forms`.
pub type FormId = u32;
/// The form of a `u8`.
pub const BYTE: FormId = 0;

pub enum Form {
    Unit,
    Bool,
    Int(Width),
    Float,
    Single,
    Char,
    Text,
    /// A borrow that isn't the value itself.
    Lent(FormId),
    List(FormId),
    /// Of its keys and of its values.
    Map(FormId, FormId),
    Tuple(Vec<FormId>),
    Range(FormId),
    Struct(Named),
    Enum(Vec<Case>, Own),
    Fun,
    /// What a borrow of a `dyn` leads to: a variant for each type that becomes one, and in it the
    /// borrow of the value.
    Dyn(Vec<FormId>),
    /// An open file, which is a pointer for a built program.
    Pointer,
    /// A chain that a name keeps.
    Walk,
    /// An Option that is `Empty` for `None`, and else what is in its `Some`.
    Bare(FormId),
    /// The value itself. The engine has only one thread, so nothing else can change it meanwhile.
    Atomic(FormId),
}

/// A struct: its name, and its fields with their names.
pub struct Named {
    pub name: String,
    pub fields: Vec<(String, FormId)>,
    pub own: Own,
    /// It is shown as what is in it.
    pub collection: Option<Collection>,
    /// It is shown as its `Display` shows it.
    pub is_duration: bool,
}

pub struct Case {
    pub name: String,
    /// Are its fields written with their names?
    pub is_record: bool,
    pub fields: Vec<(String, FormId)>,
}

/// The functions of an `impl Clone`, an `impl Eq` and an `impl Ord`.
#[derive(Default, Clone, Copy)]
pub struct Own {
    pub clone: Option<u32>,
    pub eq: Option<u32>,
    pub cmp: Option<u32>,
    /// The type is `Copy`, so the last two get copies and not borrows.
    pub is_copied: bool,
}
