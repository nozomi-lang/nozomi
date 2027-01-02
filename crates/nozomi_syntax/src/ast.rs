//! The program, as the compiler works on it.
//!
//! `tree` keeps every byte for the formatter; this keeps only meaning. Every node that can fail at run time or
//! in the checker carries a `Span`, a byte range in its file.

use crate::table::{HashMap, HashSet};
use crate::whole::Whole;
use std::sync::Arc;

pub type Span = std::ops::Range<usize>;

/// What a number can end in: `5u32`.
pub const NUMBER_TYPES: [&str; 14] =
    ["i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32", "f64"];

/// The last name of a `use` path that ends in `.*`.
pub const EVERYTHING: &str = "*";

/// `Crate.Order.ship`, the whole of it even where `ship` is one of several.
#[derive(Debug, Clone)]
pub struct UsedName {
    pub path: Vec<String>,
    /// The `use` line, or only the name if there are several.
    pub span: Span,
}

/// Another name for a type of a Rust crate, in front of a function.
#[derive(Clone, Debug)]
pub struct Aliased {
    pub params: Vec<String>,
    pub ty: Type,
    /// The same, with the parameters that have a default. That counts only if nothing else says
    /// what they are.
    pub open: Option<(Vec<String>, Type)>,
    /// Is it only the type that the value should have? Then it chooses between several functions of
    /// this name, and says nothing else.
    pub is_guess: bool,
}

/// A name such as `Strng`, which is no type.
#[derive(Clone, Debug)]
pub struct UnknownType {
    /// Where it is written first: another name for a type can be used far away from there.
    pub at: Span,
    /// `String`, if the file has such a type.
    pub near: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct File {
    pub items: Vec<Stmt>,
    pub interfaces: Vec<Interface>,
    /// The standard library's part of the text.
    pub library: Vec<Span>,
    /// The parts that come from other packages: nobody can act on a warning there.
    pub other_packages: Vec<Span>,
    /// Methods of Rust types that can't be used yet, `Rust.regex.Regex.f`,
    /// and why.
    pub refused: HashMap<String, String>,
    /// The types of Rust crates that the program never names.
    pub unnamed: HashSet<String>,
    /// The functions and fields of Rust crates that give a list of a fixed length, and that
    /// length: a number, or the name of the type parameter that is one. For the list in a
    /// tuple, it is `Rust.regex.Captures.extract.1`.
    pub lengths: HashMap<String, String>,
    pub uses_crates: bool,
    /// What another name for a Rust type stands for, where it is used: the
    /// `Vector3` of `Vector3.new`, and the parameters that this leaves open.
    pub aliased: HashMap<Span, Aliased>,
    /// The function that some type parameters of Rust functions can be, by the
    /// name of a bound on them.
    pub shapes: HashMap<String, Type>,
    /// Which types have a trait of a Rust crate that a function asks for, by the name
    /// of the bound: `asked Rust.serde.Serialize`.
    pub rust_traits: HashMap<String, Vec<Having>>,
    /// The methods that a Rust trait gives a type: `Rust.(map).0` for one of Nozomi's own, and
    /// `Rust.shapes.Cup.level#1` for one of a crate.
    pub trait_methods: HashMap<String, TraitMethod>,
    /// A method of a trait that the program implements, by `Rust.my_engine.System.step`: how
    /// Rust writes it, and how an `impl` here does.
    pub rust_signatures: HashMap<String, [String; 2]>,
    /// The associated types of Rust's traits, by a name such as
    /// `Rust.<shapes.Shape>.Side`, and what each impl says they are.
    pub families: HashMap<String, Vec<Family>>,
    pub tests: Vec<Test>,
    /// An expression from the command line, where a whole number is an `i64` if nothing
    /// says otherwise.
    pub is_eval: bool,
    /// The methods with a name of their own, since another trait has one of the same name:
    /// `level#Heat`.
    pub shared_names: HashSet<String>,
    /// The files that see each trait of the program and its packages, if a method has such a name.
    pub trait_files: HashMap<String, Arc<[Span]>>,
    /// The names in the places of types that no type has.
    pub unknown_types: HashMap<String, UnknownType>,
    /// For a name in the code that nothing outside its function has, the nearest one that
    /// something has: `print` for `pirnt`.
    pub near_names: HashMap<String, String>,
    /// The comments that are only a number or a name, as in `total // 2`.
    pub short_comments: Vec<Comment>,
}

#[derive(Debug, Clone)]
pub struct Comment {
    /// Where the code before it ends: with the `)` that close there, and without.
    pub after: Span,
    pub start: usize,
    pub word: String,
}

/// A method that a type has from a Rust trait.
#[derive(Debug, Clone, Default)]
pub struct TraitMethod {
    /// `Rust.futures.StreamExt`
    pub name: String,
    /// The files that name the trait. Its methods are only there in those.
    pub files: Vec<Span>,
    /// A trait such as `Iterator`, which Rust knows without a `use`.
    pub is_known: bool,
    /// Why it can't be used yet.
    pub refused: Option<String>,
    /// What the type has to have, if this is for any type: the `Stream` of `impl<T: Stream> StreamExt for T`.
    pub asks: Vec<String>,
}

/// The types that an `impl` of a Rust trait is for.
#[derive(Debug, Clone, PartialEq)]
pub enum Having {
    /// All that have these traits.
    With(Vec<String>),
    /// `Vector`, and what goes for the types in its brackets.
    Type(String, Vec<Having>),
}

/// `impl<T> Store<T> for Rows { type Buffer = Vector<T> }`: with `Rows` and `T`
/// as its `args`, `Buffer` is a `Vector<T>`.
#[derive(Debug, Clone)]
pub struct Family {
    pub params: Vec<String>,
    pub args: Vec<Type>,
    pub is: Type,
}

/// A function with `#[test]` above it.
#[derive(Debug, Clone)]
pub struct Test {
    /// `Order.adds_tax`
    pub name: String,
    pub span: Span,
}

/// What a module's `.nzi` file leaves private about its types. Names
/// of functions and types are settled before this, by `link.rs`.
#[derive(Debug, Clone, Default)]
pub struct Interface {
    /// `order.nzi`. Empty for a module without one, of which other packages see
    /// nothing.
    pub file: String,
    /// Where everything is visible: the module's own files.
    pub inside: Arc<[Span]>,
    /// Where a `package val` is: the files of its package. Its modules share the list.
    pub package: Arc<[Span]>,
    pub types: HashMap<String, Listed>,
    /// The functions and constants it lists.
    pub functions: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Listed {
    /// A struct listed without its fields is abstract.
    pub fields: bool,
    pub methods: HashSet<String>,
    /// Those that only the module's package can use.
    pub in_package: HashSet<String>,
    /// Its line has a derive of a Rust crate, which gives it methods.
    pub has_rust_derive: bool,
}

// ------------------------------------------------------------- items

#[derive(Debug, Clone)]
pub struct Attribute {
    /// Empty for the type itself, otherwise a field, variant or Variant.field.
    pub member: String,
    /// `/// …`, and not `#[…]`.
    pub is_doc: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct StructDef {
    pub name: String,
    pub generics: Vec<String>,
    pub fields: Vec<(String, Type)>,
    pub deriving: Vec<String>,
    pub attributes: Vec<Attribute>,
    /// It was `type UserId = distinct u64`.
    pub is_distinct: bool,
    /// It is in an `extern` block. One without fields is only used behind a pointer.
    pub is_c: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct EnumDef {
    pub name: String,
    pub generics: Vec<String>,
    pub variants: Vec<VariantDef>,
    pub attributes: Vec<Attribute>,
    pub deriving: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct VariantDef {
    pub name: String,
    pub payload: VariantPayload,
    /// `| Read Io.Error from`: `?` converts into this variant.
    pub from: bool,
}

#[derive(Debug, Clone)]
pub enum VariantPayload {
    None,
    Tuple(Vec<Type>),
    Record(Vec<(String, Type)>),
}

#[derive(Debug, Clone)]
pub struct ImplDef {
    /// `impl Iterator for Countdown`: the trait.
    pub trait_name: Option<Type>,
    pub ty: Type,
    /// `impl<T: Eq> Eq for Pair<T>`
    pub bounds: Vec<Bound>,
    pub items: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TraitDef {
    pub name: String,
    /// `trait Shape: Named`: what every `Shape` must be too.
    pub supers: Vec<String>,
    pub items: Vec<Stmt>,
    pub span: Span,
}

/// A `let` that takes parameters: a function or a method.
#[derive(Debug, Clone)]
pub struct FnDef {
    /// `unsafe let`: a call must be inside `unsafe`.
    pub is_unsafe: bool,
    /// `let async`: a call gives a future, and `ret` is what awaiting that
    /// gives.
    pub is_async: bool,
    pub name: String,
    pub generics: Vec<String>,
    pub receiver: Option<Receiver>,
    /// `let now () = …`: takes no arguments and is called by naming it.
    pub unit_param: bool,
    pub params: Vec<Param>,
    pub ret: Option<Type>,
    pub body: Expr,
    pub span: Span,
    /// `let largest<T: Shape> …`: the bounds on its type parameters.
    pub bounds: Vec<Bound>,
    /// The `self` of its `val` line, if it has one in an interface.
    pub listed_self: Option<ListedSelf>,
    /// Is its line in an interface an `ignorable val`?
    pub is_ignorable: bool,
    /// The parameters of a Rust function, by place, whose Vector can be any iterator with
    /// such items.
    pub walks: Vec<usize>,
    /// The docs of `main` and of each of its parameters, for `--help`, with their defaults.
    /// Empty for other functions.
    pub docs: Vec<String>,
    /// A function of a C library, which the last part of `name` is the name of. It has no body.
    pub is_c: bool,
    /// A `const fn` of a Rust crate, or a constant of one: a `const` can use it.
    pub is_const: bool,
}

/// `extern "sqlite3" as Sqlite`: what a program uses of a C library.
#[derive(Debug, Clone)]
pub struct ExternDef {
    pub library: String,
    pub name: String,
    /// Its `val` lines and structs.
    pub items: Vec<Stmt>,
    /// The first line.
    pub span: Span,
}

/// `&mut self { log }`: the method borrows only these fields.
#[derive(Debug, Clone)]
pub struct ListedSelf {
    /// `None` for `&mut self`, which borrows all of them.
    pub fields: Option<Vec<String>>,
    pub span: Span,
}

/// A type parameter and the traits it must implement: `T: Shape + Eq`.
#[derive(Debug, Clone)]
pub struct Bound {
    pub param: String,
    pub traits: Vec<String>,
    /// Where each of the `traits` is written.
    pub places: Vec<Span>,
    /// `T: Container<Item = u32>`
    pub items: Vec<(String, Type)>,
}

/// `type Item = u32`. In a trait, `type Item: Eq` has a bound instead, and
/// each `impl` gives the type.
#[derive(Debug, Clone)]
pub struct TypeItem {
    pub name: String,
    pub generics: Vec<String>,
    pub bounds: Vec<String>,
    /// `type UserId = distinct u64`: a type of its own.
    pub is_distinct: bool,
    pub ty: Option<Type>,
    pub span: Span,
}

/// A `val` line: a signature in an interface or a trait.
#[derive(Debug, Clone)]
pub struct ValDef {
    pub is_unsafe: bool,
    pub name: String,
    pub bounds: Vec<Bound>,
    /// `default val`: the trait gives a body.
    pub default: bool,
    /// `package val`: other packages don't see it.
    pub in_package: bool,
    /// `ignorable val`: a call may leave the result unused.
    pub is_ignorable: bool,
    pub receiver: Option<Receiver>,
    pub listed_self: Option<ListedSelf>,
    pub params: Vec<ValParam>,
    pub ret: Type,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ValParam {
    pub label: Option<String>,
    pub ty: Type,
    /// `~dry_run:bool = false`
    pub default: Option<Expr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receiver {
    /// `&self`
    Ref,
    /// `&mut self`
    RefMut,
    /// `self`
    Value,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub pat: Pat,
    /// `~port` or `~(workers = 4)`: a labelled parameter.
    pub label: Option<String>,
    pub default: Option<Expr>,
    pub ty: Option<Type>,
}

#[derive(Debug, Clone)]
pub enum Type {
    Path {
        segments: Vec<String>,
        args: Vec<Type>,
    },
    Ref {
        mutable: bool,
        inner: Box<Type>,
    },
    /// `*mut T`, `*const T`
    Ptr {
        mutable: bool,
        inner: Box<Type>,
    },
    Tuple(Vec<Type>),
    Array {
        elem: Box<Type>,
        len: Option<Box<Expr>>,
    },
    Slice(Box<Type>),
    /// `dyn Shape`: any type with this trait. It is always behind a `&`.
    Dyn(String),
    Option(Box<Type>),
    Fn {
        params: Vec<Type>,
        ret: Box<Type>,
    },
    Infer,
}

/// The name of the type `async T`: a path with one argument. As a word of the
/// language it can't be the name of another type.
pub const ASYNC: &str = "async";
/// The type of a chain that starts with `.lazy`: `Lazy<f64>`.
pub const LAZY: &str = "Lazy";

impl Type {
    pub fn is_async(&self) -> bool {
        matches!(self, Type::Path { segments, .. } if *segments == [ASYNC])
    }

    /// `&String`
    pub fn is_lent_text(&self) -> bool {
        let Type::Ref { mutable: false, inner } = self else { return false };
        matches!(&**inner, Type::Path { segments, .. } if *segments == ["String"])
    }
}

// ------------------------------------------------------------- statements

#[derive(Debug, Clone)]
pub enum Stmt {
    Let {
        pat: Pat,
        ty: Option<Type>,
        value: Expr,
        /// `let Some x = e else fail …`
        else_: Option<Expr>,
        span: Span,
    },
    /// One `let rec … and …` group, or a single function.
    Fns {
        rec: bool,
        fns: Vec<FnDef>,
    },
    Struct(StructDef),
    Enum(EnumDef),
    Impl(ImplDef),
    Trait(TraitDef),
    Type(TypeItem),
    Const {
        name: String,
        ty: Option<Type>,
        value: Expr,
        span: Span,
    },
    /// A `val` line the parser understands.
    Val(ValDef),
    Extern(ExternDef),
    /// `mod Order`: the file `order.nz` is part of the program.
    Mod {
        name: String,
        span: Span,
    },
    /// `use Crate.Order.ship`, or several names from one place
    Use {
        names: Vec<UsedName>,
        span: Span,
    },
    /// Other `type`s, attributes on their own, and `val` lines
    /// in forms not parsed yet (`async`, views): ignored.
    Decl {
        kind: &'static str,
        span: Span,
    },
    Assign {
        target: Expr,
        op: Option<BinOp>,
        value: Expr,
        span: Span,
    },
    /// `par`: the items run on several threads.
    For {
        par: bool,
        /// `for mut`: the loop changes the items in their place.
        mutable: bool,
        pat: Pat,
        iter: Expr,
        body: Box<Expr>,
        span: Span,
    },
    While {
        cond: Expr,
        body: Box<Expr>,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        guard: Option<Expr>,
        span: Span,
    },
    Continue {
        guard: Option<Expr>,
        span: Span,
        /// Written `next if …`, which is an error.
        is_old: bool,
    },
    Break {
        guard: Option<Expr>,
        span: Span,
    },
    /// `fail e` returns `Err e`.
    Fail {
        value: Expr,
        guard: Option<Expr>,
        span: Span,
    },
    Expr(Expr),
}

// ------------------------------------------------------------- expressions

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

impl Expr {
    /// `let x =` can have its value in the next line, which makes it a block.
    pub fn on_its_own_line(&self) -> &Expr {
        match &self.kind {
            ExprKind::Block(stmts) => match stmts.as_slice() {
                [Stmt::Expr(e)] => e,
                _ => self,
            },
            _ => self,
        }
    }

    /// The closure without parentheses that takes what is written after this: `f x fun y -> y`.
    pub fn open_closure(&self) -> Option<&Expr> {
        let last = match &self.kind {
            ExprKind::Closure { body, .. } if body.span.end == self.span.end => {
                return body.open_closure().or(Some(self)).filter(|_| !matches!(body.kind, ExprKind::Block(_)));
            }
            ExprKind::Call(_, args) => &args.last()?.value,
            ExprKind::Binary(_, _, right) => right,
            ExprKind::Try { expr, label: None } | ExprKind::Await(expr) => expr,
            _ => return None,
        };
        last.open_closure().filter(|_| last.span.end == self.span.end)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    WrapAdd,
    WrapSub,
    WrapMul,
    Shl,
    /// The bits that don't fit fall out.
    WrapShl,
    Shr,
    Xor,
    And,
    Or,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Pipe,
    Compose,
}

impl BinOp {
    pub fn is_comparison(self) -> bool {
        use BinOp::*;
        matches!(self, Eq | Ne | Lt | Le | Gt | Ge)
    }
    pub fn text(self) -> &'static str {
        use BinOp::*;

        match self {
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            Rem => "%",
            WrapAdd => "+%",
            WrapSub => "-%",
            WrapMul => "*%",
            Shl => "<<",
            WrapShl => "<<%",
            Shr => ">>",
            Xor => "^",
            And => "&&",
            Or => "||",
            Eq => "==",
            Ne => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            Pipe => "|>",
            Compose => ">>",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    Deref,
}

#[derive(Debug, Clone)]
pub enum StrPart {
    Text(String),
    Hole { expr: Expr, spec: Option<String> },
}

#[derive(Debug, Clone)]
pub struct Arg {
    pub label: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct Arm {
    pub pat: Pat,
    pub guard: Option<Expr>,
    pub body: Expr,
}

#[derive(Debug, Clone)]
pub enum TryLabel {
    /// `try … else "reading #{path}"`
    Context(Box<Expr>),
    /// `try … else .Missing "port"`
    Variant { name: String, payload: Option<Box<Expr>> },
    /// `try … else wrong line`: a call that gives the error
    Error(Box<Expr>),
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Unit,
    Bool(bool),
    /// `5`, or `5u32` with its type.
    Int(Whole, Option<&'static str>),
    Float(f64, f32, Option<&'static str>),
    Char(char),
    Str(Vec<StrPart>),
    /// `sql"…"`, `re"…"`: a tag function and a raw string.
    Tagged {
        tag: String,
        parts: Vec<StrPart>,
    },
    Bytes(Vec<u8>),
    Name(String),
    /// `.Pending`: a variant whose enum comes from context.
    Variant(String),
    /// `a.b`: a field, a method (called when it takes no arguments),
    /// or an item of a module or type.
    Field(Box<Expr>, String),
    /// `f a b`
    Call(Box<Expr>, Vec<Arg>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    /// `&x`, `&mut x`: no run-time effect in the interpreter.
    Ref {
        mutable: bool,
        expr: Box<Expr>,
    },
    /// `move x`
    /// `dyn &circle`
    Dyn(Box<Expr>),
    Move(Box<Expr>),
    Unsafe(Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Tuple(Vec<Expr>),
    Array(Vec<Expr>),
    Struct {
        name: Vec<String>,
        fields: Vec<(String, Expr)>,
    },
    RecordUpdate {
        base: Box<Expr>,
        fields: Vec<(String, Expr)>,
    },
    /// `fun x (y: u32) -> …`: `types` has one entry per parameter. `.name`,
    /// `_ + 1` and `(+)` are closures too.
    Closure {
        params: Vec<Pat>,
        types: Vec<Option<Type>>,
        unit: bool,
        body: Box<Expr>,
    },
    /// `function | pat -> … | pat -> …`
    Function(Vec<Arm>),
    If {
        cond: Box<Expr>,
        then: Box<Expr>,
        else_: Option<Box<Expr>>,
    },
    IfLet {
        pat: Pat,
        value: Box<Expr>,
        then: Box<Expr>,
        else_: Option<Box<Expr>>,
    },
    Match {
        scrutinee: Box<Expr>,
        arms: Vec<Arm>,
    },
    Block(Vec<Stmt>),
    Try {
        expr: Box<Expr>,
        label: Option<TryLabel>,
    },
    Await(Box<Expr>),
    /// `a..b`, and `a..=b` with `b` in it.
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        inclusive: bool,
    },
    /// The end of what is indexed, in `xs[2..]`.
    End,
    /// `...` in a body, or a typed hole `???`.
    Todo,
    /// `Process.exit code`, which only the linker makes. Nothing runs after it.
    Exit(Box<Expr>),
}

// ------------------------------------------------------------- patterns

#[derive(Debug, Clone)]
pub struct Pat {
    pub kind: PatKind,
    pub span: Span,
}

/// The `..rest` of a list pattern, whose name stands for a borrowed part, or only the `..`.
#[derive(Debug, Clone)]
pub struct Rest {
    pub name: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum PatKind {
    Wild,
    Bind {
        name: String,
        mutable: bool,
    },
    Lit(Box<Expr>),
    /// `'a'..='z'`, of written numbers or characters.
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        inclusive: bool,
    },
    Tuple(Vec<Pat>),
    /// `.Shipped at`, `Some x`, `Job.Queued`; `record` for `.Rect { w, .. }`.
    Variant {
        /// What is before the name: `Job`. Later the whole name of that enum. An empty
        /// name after it says that the whole can be that struct of a crate: `Reverse x`.
        path: Vec<String>,
        name: String,
        args: Vec<Pat>,
        record: Option<(Vec<(String, Pat)>, bool)>,
    },
    /// `Point { x, y, .. }` or `{ width, height, .. }` (`name` empty).
    Struct {
        name: String,
        fields: Vec<(String, Pat)>,
        rest: bool,
    },
    /// `[a, b]`, `[_, ..]`, `[first, ..rest]`.
    Slice {
        before: Vec<Pat>,
        rest: Option<Rest>,
        after: Vec<Pat>,
    },
    Or(Vec<Pat>),
    As(Box<Pat>, String),
    Unit,
}

pub fn type_last_name(t: &Type) -> Option<String> {
    match t {
        Type::Path { segments, .. } => segments.last().cloned(),
        Type::Ref { inner, .. } => type_last_name(inner),
        Type::Option(_) => Some("Option".into()),
        _ => None,
    }
}

pub fn is_item(s: &Stmt) -> bool {
    matches!(
        s,
        Stmt::Fns { .. }
            | Stmt::Struct(_)
            | Stmt::Enum(_)
            | Stmt::Impl(_)
            | Stmt::Trait(_)
            | Stmt::Type(_)
            | Stmt::Extern(_)
            | Stmt::Decl { .. }
            | Stmt::Mod { .. }
            | Stmt::Use { .. }
            | Stmt::Val(_)
    )
}

/// Does the body use `try` or `fail` outside nested closures and functions?
pub fn fn_is_fallible(f: &FnDef) -> bool {
    expr_fallible(&f.body)
}

fn expr_fallible(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Try { .. } => true,
        ExprKind::Closure { .. } | ExprKind::Function(_) => false,
        ExprKind::Field(a, _)
        | ExprKind::Unary(_, a)
        | ExprKind::Move(a)
        | ExprKind::Dyn(a)
        | ExprKind::Unsafe(a)
        | ExprKind::Await(a) => expr_fallible(a),
        ExprKind::Ref { expr, .. } => expr_fallible(expr),
        ExprKind::Call(f, args) => expr_fallible(f) || args.iter().any(|a| expr_fallible(&a.value)),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => expr_fallible(a) || expr_fallible(b),
        ExprKind::Range { start, end, .. } => expr_fallible(start) || expr_fallible(end),
        ExprKind::Tuple(items) | ExprKind::Array(items) => items.iter().any(expr_fallible),
        ExprKind::Struct { fields, .. } | ExprKind::RecordUpdate { fields, .. } => {
            fields.iter().any(|(_, e)| expr_fallible(e))
        }
        ExprKind::If { cond, then, else_ } => {
            expr_fallible(cond) || expr_fallible(then) || else_.as_ref().is_some_and(|e| expr_fallible(e))
        }
        ExprKind::IfLet { value, then, else_, .. } => {
            expr_fallible(value) || expr_fallible(then) || else_.as_ref().is_some_and(|e| expr_fallible(e))
        }
        ExprKind::Match { scrutinee, arms } => expr_fallible(scrutinee) || arms.iter().any(|a| expr_fallible(&a.body)),
        ExprKind::Block(stmts) => stmts.iter().any(stmt_fallible),
        ExprKind::Str(parts) => parts.iter().any(|p| matches!(p, StrPart::Hole { expr, .. } if expr_fallible(expr))),
        _ => false,
    }
}

fn stmt_fallible(s: &Stmt) -> bool {
    match s {
        Stmt::Fail { .. } => true,
        Stmt::Let { value, else_, .. } => expr_fallible(value) || else_.as_ref().is_some_and(expr_fallible),
        Stmt::Assign { target, value, .. } => expr_fallible(target) || expr_fallible(value),
        Stmt::For { iter, body, .. } => expr_fallible(iter) || expr_fallible(body),
        Stmt::While { cond, body, .. } => expr_fallible(cond) || expr_fallible(body),
        Stmt::Return { value, guard, .. } => {
            value.as_ref().is_some_and(expr_fallible) || guard.as_ref().is_some_and(expr_fallible)
        }
        Stmt::Expr(e) => expr_fallible(e),
        _ => false,
    }
}
