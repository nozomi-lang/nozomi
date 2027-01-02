//! Shared AST navigation, symbol indexing, type formatting, and doc comment
//! extraction for `hover` and `definition`.

use crate::lsp::references::is_in_hole;
use crate::lsp::std_cache::StdCache;
use nozomi_compiler::ast::*;
use nozomi_compiler::build::{expr_kind_tag, Analysis};
use nozomi_compiler::check::open_types::{borrows_of_closure, type_of_fun};
use nozomi_compiler::check::{builtin_signature, Ty, INTS};
use nozomi_compiler::link::shared_names::without_traits;
use nozomi_compiler::link::{
    built_in_type, doc_above_line, short_name, written_name, ModuleScope, Sources, UseTarget, CORE_MAP, CORE_STRING,
    CORE_VECTOR,
};
use nozomi_compiler::prelude::PRELUDE;
use nozomi_compiler::program::same_file;
use nozomi_compiler::rust_crates::{is_foreign, trait_method, ASKED};
use nozomi_syntax::lexer::{lex, Keyword, Lexed, TokenKind};
use nozomi_syntax::parser::is_made_up;
use nozomi_syntax::table::{HashMap, New};
use std::borrow::Cow;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// What symbol or AST entity sits under a cursor position.
pub enum Resolved<'a> {
    Fn {
        def: &'a FnDef,
        owner: Option<&'a str>,
        at_span: Span,
    },
    Local {
        name: String,
        mutable: bool,
        def_span: Span,
        ty: Option<Ty>,
        borrow: Option<Cow<'a, Type>>,
        at_span: Span,
    },
    Const {
        name: &'a str,
        written_ty: Option<&'a Type>,
        value: &'a Expr,
        def_span: Span,
        at_span: Span,
    },
    Struct {
        def: &'a StructDef,
        at_span: Span,
    },
    Enum {
        def: &'a EnumDef,
        at_span: Span,
    },
    Trait {
        def: &'a TraitDef,
        at_span: Span,
    },
    TypeAlias {
        def: &'a TypeItem,
        at_span: Span,
    },
    Field {
        of: Fields<'a>,
        field_name: &'a str,
        field_ty: &'a Type,
        instantiated: Option<Ty>,
        at_span: Span,
    },
    Variant {
        enum_def: &'a EnumDef,
        variant: &'a VariantDef,
        at_span: Span,
    },
    TraitVal {
        val: &'a ValDef,
        at_span: Span,
    },
    BuiltinMethod {
        name: String,
        sig: &'static str,
        is_static: bool,
        std_def: Option<(&'a FnDef, &'a str)>,
        /// The type that has it.
        of: String,
        at_span: Span,
    },
    Module {
        name: String,
        target_span: Span,
        at_span: Span,
    },
    InterfaceJump {
        target_span: Span,
        at_span: Span,
    },
    /// The `T` of `let largest<T: Ord>`.
    TypeParam {
        def_span: Span,
        at_span: Span,
    },
    /// A name of the language itself: `print`, `Ok`, `usize`, a Rust crate.
    /// It has no place in the program to jump to, only something to say.
    Language {
        code: String,
        doc: String,
        at_span: Span,
    },
    /// The `total` of `Order { total }`: a field, and the variable of the same
    /// name.
    Both {
        field: Option<Box<Resolved<'a>>>,
        local: Box<Resolved<'a>>,
    },
    /// The word that is being written, which [`CURSOR`] stands for.
    Cursor {
        place: Place,
        locals: Vec<LocalEntry<'a>>,
    },
}

/// What has fields: a struct, or a variant as `If { test: Expr }`.
#[derive(Clone, Copy)]
pub enum Fields<'a> {
    Struct(&'a StructDef),
    Variant(&'a EnumDef, &'a VariantDef),
}

impl<'a> Fields<'a> {
    pub fn all(self) -> &'a [(String, Type)] {
        match self {
            Fields::Struct(def) => &def.fields,
            Fields::Variant(_, VariantDef { payload: VariantPayload::Record(fields), .. }) => fields,
            Fields::Variant(..) => &[],
        }
    }

    pub fn name_of_type(self) -> &'a str {
        match self {
            Fields::Struct(def) => &def.name,
            Fields::Variant(def, _) => &def.name,
        }
    }

    /// Where this field is defined.
    pub fn place(self, sources: &Sources, field: &str) -> Option<Span> {
        let (of, variant) = match self {
            Fields::Struct(def) => return find_field_span(sources, &def.span, field),
            Fields::Variant(of, variant) => (of, variant),
        };
        let start = find_variant_span(sources, &of.span, &variant.name)?.end;
        let text = &sources.whole()[start..of.span.end.max(start)];
        let tokens = lex(text).tokens;
        let mut depth = 0;

        for (token, next) in tokens.iter().zip(tokens.iter().skip(1)) {
            match &text[token.range.clone()] {
                "{" | "(" | "[" => depth += 1,
                "}" if depth == 1 => return None,
                "}" | ")" | "]" => depth -= 1,
                name if depth == 1 && name == field && &text[next.range.clone()] == ":" => {
                    return Some(start + token.range.start..start + token.range.end);
                }
                _ => {}
            }
        }

        None
    }
}

/// Stands for the word at the cursor, so that a line that isn't finished has
/// something to check.
pub const CURSOR: &str = "word_at_the_cursor";

pub fn is_cursor(name: &str) -> bool {
    name.eq_ignore_ascii_case(CURSOR)
}

/// What can be written at the cursor.
pub enum Place {
    Name,
    /// `order.…`
    MemberOf(Ty),
    /// `Json.…` or `Status.…`
    ItemOf(String),
    /// `Order { … }` or `.If { … }`: the type, the variant, and the fields that are there already.
    FieldOf(String, Option<String>, Vec<String>),
    /// `.…`, and the enum that it is from.
    Variant(Option<String>),
    /// `| …`
    Pattern(Option<Ty>),
    /// In a line that isn't in the program, because it is broken.
    LostLine,
}

pub struct SymbolIndex<'a> {
    pub free_fns: HashMap<&'a str, &'a FnDef>,
    pub consts: HashMap<&'a str, (&'a str, Option<&'a Type>, &'a Expr, Span)>,
    pub structs: HashMap<&'a str, &'a StructDef>,
    pub enums: HashMap<&'a str, &'a EnumDef>,
    pub traits: HashMap<&'a str, &'a TraitDef>,
    pub types: HashMap<&'a str, &'a TypeItem>,
    pub methods: HashMap<String, Vec<(&'a FnDef, Option<String>)>>,
    /// The type after `impl` or `for`, for each of the `methods`.
    kinds: HashMap<String, Vec<&'a Type>>,
    /// The traits that a type implements.
    pub impls: HashMap<String, Vec<String>>,
    /// What `Deref` of a Rust type leads to, as it is written: from `Rc<T>` to `&T`.
    derefs: HashMap<String, Vec<(&'a Type, &'a Type)>>,
    /// The words of each file that was looked at, by where the file starts.
    words: RefCell<HashMap<usize, Rc<Lexed>>>,
}

impl<'a> SymbolIndex<'a> {
    /// The words of the file `text`, which starts at `start` in the program.
    fn words_of(&self, start: usize, text: &str) -> Rc<Lexed> {
        self.words.borrow_mut().entry(start).or_insert_with(|| Rc::new(lex(text))).clone()
    }

    pub fn build(file: &'a File) -> Self {
        let mut idx = SymbolIndex {
            free_fns: HashMap::new(),
            consts: HashMap::new(),
            structs: HashMap::new(),
            enums: HashMap::new(),
            traits: HashMap::new(),
            types: HashMap::new(),
            methods: HashMap::new(),
            kinds: HashMap::new(),
            impls: HashMap::new(),
            derefs: HashMap::new(),
            words: RefCell::new(HashMap::new()),
        };

        for item in &file.items {
            match item {
                Stmt::Fns { fns, .. } => {
                    for f in fns {
                        idx.free_fns.insert(f.name.as_str(), f);
                    }
                }
                Stmt::Const { name, ty, value, span } => {
                    idx.consts.insert(name.as_str(), (name.as_str(), ty.as_ref(), value, span.clone()));
                }
                Stmt::Struct(s) => {
                    idx.structs.insert(s.name.as_str(), s);
                }
                Stmt::Enum(e) => {
                    idx.enums.insert(e.name.as_str(), e);
                }
                Stmt::Trait(t) => {
                    idx.traits.insert(t.name.as_str(), t);
                }
                Stmt::Type(t) => {
                    idx.types.insert(t.name.as_str(), t);
                }
                Stmt::Impl(imp) => {
                    let Some(of) = nozomi_compiler::ast::type_last_name(&imp.ty) else { continue };
                    let tr = imp.trait_name.as_ref().and_then(nozomi_compiler::ast::type_last_name);
                    idx.impls.entry(of.clone()).or_default().extend(tr.clone());

                    for member in &imp.items {
                        if let Stmt::Fns { fns, .. } = member {
                            for f in fns {
                                idx.methods.entry(of.clone()).or_default().push((f, tr.clone()));
                                idx.kinds.entry(of.clone()).or_default().push(&imp.ty);

                                if let ("deref", Some(to), true) = (f.name.as_str(), &f.ret, is_foreign(f)) {
                                    idx.derefs.entry(of.clone()).or_default().push((&imp.ty, to));
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        idx
    }

    fn is_type(&self, name: &str) -> bool {
        let is_known = self.structs.contains_key(name) || self.enums.contains_key(name);
        is_known || name.contains('.') || name.starts_with(char::is_lowercase) || core_type_for(name).is_some()
    }

    /// The methods of the type `of` that are also for this kind of it: `read` is for a
    /// `VecDeque<u8>`, and not for other ones.
    pub fn methods_for(&self, of: &str, args: &[Ty]) -> Vec<&(&'a FnDef, Option<String>)> {
        let (Some(methods), Some(kinds)) = (self.methods.get(of), self.kinds.get(of)) else { return Vec::new() };

        let fits = |kind: &Type| match kind {
            Type::Path { args: written, .. } => written.iter().zip(args).all(|(w, t)| self.fits(w, t)),
            _ => true,
        };
        methods.iter().zip(kinds).filter(|(_, kind)| fits(kind)).map(|(m, _)| m).collect()
    }

    fn fits(&self, written: &Type, t: &Ty) -> bool {
        match (written, t) {
            (Type::Path { segments, args }, _) if args.is_empty() && !self.is_type(&segments.join(".")) => true,
            (Type::Path { segments, args }, Ty::Con(name, of)) => {
                segments.join(".") == *name && args.iter().zip(of).all(|(w, t)| self.fits(w, t))
            }
            (Type::Path { .. }, Ty::Tuple(_) | Ty::Fn(..) | Ty::Param(_)) => false,
            _ => true,
        }
    }

    /// The type that the declaration of a Rust type writes, with what its parameters stand for.
    fn type_of(&self, written: &Type, given: &HashMap<String, Ty>) -> Option<Ty> {
        let all = |written: &[Type]| written.iter().map(|t| self.type_of(t, given)).collect::<Option<Vec<Ty>>>();

        Some(match written {
            Type::Path { segments, args } => {
                let name = segments.join(".");

                match given.get(&name) {
                    Some(t) => t.clone(),
                    None if self.is_type(&name) => Ty::Con(name, all(args)?),
                    None => return None,
                }
            }
            Type::Ref { inner, .. } => self.type_of(inner, given)?,
            Type::Tuple(parts) => Ty::Tuple(all(parts)?),
            Type::Option(inner) => Ty::Con("Option".into(), vec![self.type_of(inner, given)?]),
            Type::Slice(elem) | Type::Array { elem, .. } => Ty::Con("Vector".into(), vec![self.type_of(elem, given)?]),
            _ => return None,
        })
    }

    /// Look up a method `name` on type `ty_name`, falling back to `std/core/*`
    /// for built-in `Vector`, `String`, and `Map`.
    pub fn find_method(&self, ty_name: &str, name: &str) -> Option<(&'a FnDef, &'a str)> {
        // A method of the type itself comes before one that it has for a trait.
        let check = |key: &str| {
            let named = self.methods.get(key)?.iter().filter(|(f, _)| f.name == name);
            named.min_by_key(|(_, tr)| tr.is_some()).map(|(f, _)| *f)
        };

        if let Some(f) = check(ty_name) {
            return Some((f, self.owner_key(ty_name)));
        }

        if let Some(core) = core_type_for(ty_name) {
            if let Some(f) = check(core) {
                return Some((f, core));
            }
        }

        self.method_of_rust(ty_name, name).map(|f| (f, self.owner_key(ty_name)))
    }

    /// A method that Rust has for a type of Nozomi's own, such as the `shuffle` of a Vector.
    fn method_of_rust(&self, ty_name: &str, name: &str) -> Option<&'a FnDef> {
        let versions = (0..).map_while(|i| self.free_fns.get(format!("Rust.({name}).{i}").as_str()));
        let is_for = |t: &Type| nozomi_compiler::ast::type_last_name(t).is_some_and(|n| n == ty_name);
        let mut found = versions.filter(|f| f.params.first().and_then(|p| p.ty.as_ref()).is_some_and(is_for));
        found.next().copied()
    }

    fn owner_key(&self, ty_name: &str) -> &'a str {
        if let Some(s) = self.structs.get(ty_name) {
            return s.name.as_str();
        }

        if let Some(e) = self.enums.get(ty_name) {
            return e.name.as_str();
        }

        if let Some(core) = core_type_for(ty_name) {
            return core;
        }

        ""
    }

    pub fn find_struct(&self, ty_name: &str) -> Option<&'a StructDef> {
        self.structs.get(ty_name).copied().or_else(|| core_type_for(ty_name).and_then(|c| self.structs.get(c).copied()))
    }

    /// The methods of a type parameter: those of its bounds, and of the traits
    /// that these build on.
    pub fn bound_methods(&self, analysis: &Analysis, param: u32) -> Vec<&'a ValDef> {
        self.trait_methods(analysis.params.get(param as usize).map(|p| p.1.clone()).unwrap_or_default())
    }

    /// Is it the `I` of `<I: Iterator>`, or has its trait `Iterator` above it?
    pub fn is_iterator(&self, analysis: &Analysis, param: u32) -> bool {
        let bounds = analysis.params.get(param as usize).map(|p| p.1.clone()).unwrap_or_default();
        let is_one = |names: &[String]| names.iter().any(|name| name == "Iterator");
        is_one(&bounds) || self.with_supers(bounds).iter().any(|def| is_one(&def.supers))
    }

    /// Can two of these be compared, with `cmp` and `<`?
    pub fn has_order(&self, analysis: &Analysis, t: &Ty) -> bool {
        let is_ord = |all: &[String]| all.iter().any(|tr| tr == "Ord");

        match t {
            Ty::Tuple(parts) => parts.iter().all(|t| self.has_order(analysis, t)),
            Ty::Param(p) => analysis.params.get(*p as usize).is_some_and(|p| is_ord(&p.1)),
            Ty::Var(v) => analysis.numbers.get(v) == Some(&"whole number"),
            Ty::Con(of, args) => {
                let of = of.as_str();
                let derived = self.structs.get(of).map(|s| &s.deriving).or(self.enums.get(of).map(|e| &e.deriving));
                let has_it = matches!(of, "bool" | "char" | "String" | "Vector" | "Option" | "Result")
                    || INTS.contains(&of)
                    || derived.into_iter().chain(self.impls.get(of)).any(|all| is_ord(all));
                has_it && args.iter().all(|t| self.has_order(analysis, t))
            }
            _ => false,
        }
    }

    pub fn vals_of(&self, tr: &str) -> Vec<&'a ValDef> {
        self.trait_methods(vec![tr.to_string()])
    }

    /// What a type has from the traits that it implements.
    pub fn methods_from_traits(&self, of: &str) -> Vec<&'a ValDef> {
        self.trait_methods(self.impls.get(of).cloned().unwrap_or_default())
    }

    fn trait_methods(&self, names: Vec<String>) -> Vec<&'a ValDef> {
        let items = self.with_supers(names).into_iter().flat_map(|def| &def.items);
        items.filter_map(|i| if let Stmt::Val(v) = i { Some(v) } else { None }).collect()
    }

    fn with_supers(&self, mut names: Vec<String>) -> Vec<&'a TraitDef> {
        let mut traits = Vec::new();
        let mut at = 0;

        while let Some(name) = names.get(at) {
            if let Some(&def) = self.traits.get(name.as_str()) {
                traits.push(def);
                let new: Vec<String> = def.supers.iter().filter(|s| !names.contains(s)).cloned().collect();
                names.extend(new);
            }

            at += 1;
        }

        traits
    }

    pub fn resolve_item(&self, full: &str, at_span: Span) -> Option<Resolved<'a>> {
        if let Some(&def) = self.free_fns.get(full) {
            return Some(Resolved::Fn { def, owner: None, at_span });
        }

        if let Some(&(name, written_ty, value, ref def_span)) = self.consts.get(full) {
            return Some(Resolved::Const { name, written_ty, value, def_span: def_span.clone(), at_span });
        }

        if let Some(def) = self.find_struct(full) {
            return Some(Resolved::Struct { def, at_span });
        }

        if let Some(&def) = self.enums.get(full) {
            return Some(Resolved::Enum { def, at_span });
        }

        if let Some(&def) = self.traits.get(full) {
            return Some(Resolved::Trait { def, at_span });
        }

        if let Some(&def) = self.types.get(full) {
            return Some(Resolved::TypeAlias { def, at_span });
        }

        None
    }

    /// What a `use` brings in. Of a trait of a crate, the program can have only the name.
    fn resolve_used(&self, full: &str, at_span: Span) -> Option<Resolved<'a>> {
        let of_crate = || full.starts_with("Rust.").then(|| crate_name(full, at_span.clone()));
        self.resolve_item(full, at_span.clone()).or_else(of_crate)
    }
}

pub fn core_type_for(ty_name: &str) -> Option<&'static str> {
    match ty_name {
        "Vector" => Some(CORE_VECTOR),
        "String" => Some(CORE_STRING),
        "Map" => Some(CORE_MAP),
        _ => None,
    }
}

/// Locate `doc_path` in `analysis.sources` and return its `(file_range, file_text)`.
pub fn find_source_file<'a>(analysis: &'a Analysis, doc_path: &Path, std_cache: &StdCache) -> Option<(Span, &'a str)> {
    let doc_str = doc_path.to_string_lossy();
    let std_key = std_cache.std_key(doc_path);
    analysis.sources.files().find_map(|(path, text, range)| {
        let matches = same_file(path, &doc_str) || std_key.as_deref() == Some(path);
        matches.then_some((range, text))
    })
}

/// Resolve whatever symbol lies at `byte_offset` inside `doc_path`.
pub fn resolve_at<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    doc_path: &Path,
    byte_offset: usize,
    std_cache: &StdCache,
) -> Option<Resolved<'a>> {
    let (file_range, file_text) = find_source_file(analysis, doc_path, std_cache)?;
    let offset = adjust_offset(file_text, byte_offset);
    let offset = same_event(file_text, offset).unwrap_or(offset);
    let global = file_range.start + offset;

    // 1. `mod Foo` lines
    for (mod_span, target_span) in &analysis.mod_targets {
        if contains(mod_span, global) {
            let text = analysis.sources.text(mod_span).trim();
            let name = text.strip_prefix("mod").unwrap_or(text).trim().to_string();
            return Some(Resolved::Module { name, target_span: target_span.clone(), at_span: mod_span.clone() });
        }
    }

    // 2. `use ...` lines
    for (use_span, target) in &analysis.use_targets {
        if contains(use_span, global) {
            let (word, span) = word_at(file_text, offset)?;

            // The `std` and `rc` of `use Rust.std.rc.Rc`.
            if let Some(found) = rust_name(file_text, &span, &file_range) {
                return Some(found);
            }

            // `Crate.Account` in `use Crate.Account.open`
            if file_range.start + span.end < use_span.end {
                return resolve_module_name(
                    analysis,
                    None,
                    word,
                    file_range.start + span.start..file_range.start + span.end,
                );
            }

            return match target {
                UseTarget::Module(target_span) => {
                    let name = analysis.sources.text(use_span).trim().to_string();
                    Some(Resolved::Module { name, target_span: target_span.clone(), at_span: use_span.clone() })
                }
                UseTarget::Item(full) => idx.resolve_used(full, use_span.clone()),
                UseTarget::RustModule(full) => {
                    Some(crate_name(full, file_range.start + span.start..file_range.start + span.end))
                }
            };
        }
    }

    // 3. Reverse `.nzi` -> `.nz` jump when cursor is on a `val` / abstract `struct` in `.nzi`
    for (impl_span, nzi_span) in &analysis.interface_spans {
        if contains(nzi_span, global) {
            if let Some((word, word_span)) = word_at(file_text, offset) {
                let gword = file_range.start + word_span.start..file_range.start + word_span.end;
                // Only on the name that it declares, not on a type after that.
                let first_line = analysis.sources.text(nzi_span).lines().next().unwrap_or("");
                let mut tokens = lex(first_line).tokens.into_iter();
                let is_val = |t: &nozomi_syntax::lexer::Token| {
                    matches!(t.kind, TokenKind::Keyword(Keyword::Val | Keyword::Struct | Keyword::Const))
                };
                let declared = tokens.find(is_val).and_then(|_| tokens.next());

                if declared
                    .is_some_and(|t| nzi_span.start + t.range.start == gword.start && word.len() == t.range.len())
                {
                    return Some(Resolved::InterfaceJump { target_span: impl_span.clone(), at_span: gword });
                }

                if let Some((label, _)) = label_at(file_text, offset) {
                    let methods = idx.methods.values().flatten().map(|m| m.0);
                    let def = idx.free_fns.values().copied().chain(methods).find(|f| f.span == *impl_span)?;
                    return param_of(
                        analysis,
                        &Resolved::Fn { def, owner: None, at_span: gword.clone() },
                        label,
                        gword,
                    );
                }
            }
        }
    }

    // The `orders` of `&self { orders }`, in an interface.
    for (of, methods) in &idx.methods {
        let listed = methods.iter().filter_map(|(f, _)| f.listed_self.as_ref()).find(|l| contains(&l.span, global));

        if let Some(field) = listed.and_then(|l| l.fields.as_ref()) {
            let (word, span) = word_at(file_text, offset)?;
            let at_span = file_range.start + span.start..file_range.start + span.end;
            return field
                .iter()
                .any(|f| f == word)
                .then(|| field_of(idx.find_struct(of).map(Fields::Struct), word, &at_span))
                .flatten();
        }
    }

    // An `extern` block is a module in the one of its file.
    let scopes = analysis.module_scopes.iter();
    let scope = scopes
        .filter(|s| s.range.contains(&global) || s.interface_range.as_ref().is_some_and(|r| r.contains(&global)))
        .min_by_key(|s| s.range.len());

    // 4. Walk AST items inside this file.
    match walk_items(analysis, idx, scope, &file_range, file_text, offset) {
        None | Some(Resolved::Cursor { place: Place::LostLine, .. }) => {}
        found => return found,
    }

    // 5. Fallback: resolve the identifier / dotted path under the cursor in module scope (e.g. in `.nzi` types).
    resolve_word_in_scope(analysis, idx, scope, &file_range, file_text, offset)
}

fn walk_items<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    scope: Option<&ModuleScope>,
    file_range: &Span,
    file_text: &str,
    offset: usize,
) -> Option<Resolved<'a>> {
    let global = file_range.start + offset;
    let mut locals = Vec::new();
    let mut items = analysis.file.items.iter().filter(|item| !is_from_crate(item));
    items.find_map(|item| walk_top_item(analysis, idx, scope, file_range, file_text, offset, global, item, &mut locals))
}

/// The local names at a place in a line that is so broken that the parser left it out, the
/// nearest first. `None` if the line is in the program.
pub fn locals_of_lost_line<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    file_range: &Span,
    file_text: &str,
    offset: usize,
) -> Option<Vec<LocalEntry<'a>>> {
    match walk_items(analysis, idx, None, file_range, file_text, offset)? {
        Resolved::Cursor { place: Place::LostLine, mut locals } => {
            locals.retain(|local| local.span.start < file_range.start + offset);
            Some(locals)
        }
        _ => None,
    }
}

/// The arms of a `select` that wait for the same event, `| … <- jobs.recv`,
/// wait once, so only the first one is in the tree. This is the place in it
/// that a place in a later arm stands for.
fn same_event(text: &str, offset: usize) -> Option<usize> {
    let event = |line: &'_ str| -> Option<Span> {
        let start = line.trim_start().starts_with('|').then(|| line.find(" <- "))?? + 4;
        let end = line[start..].find(" when ").or_else(|| line[start..].find(" ->"))?;
        Some(start..start + end)
    };

    let start = text[..offset].rfind('\n')? + 1;
    let line = text[start..].lines().next()?;
    let here = event(line)?;
    let indent = |l: &str| l.len() - l.trim_start().len();

    if !here.contains(&(offset - start)) {
        return None;
    }

    let mut at = start;
    let mut first = None;

    for earlier in text[..start - 1].rsplit('\n') {
        at -= earlier.len() + 1;

        if !earlier.trim().is_empty() && indent(earlier) < indent(line) {
            break;
        }

        if indent(earlier) == indent(line) {
            first = event(earlier).filter(|e| earlier[e.clone()] == line[here.clone()]).map(|e| at + e.start).or(first);
        }
    }

    Some(first? + offset - start - here.start)
}

#[derive(Clone)]
pub struct LocalEntry<'a> {
    pub name: &'a str,
    pub mutable: bool,
    span: Span,
    pub ty: Option<Ty>,
    pub written_ty: Option<Cow<'a, Type>>,
    pub fn_def: Option<&'a FnDef>,
}

impl<'a> LocalEntry<'a> {
    pub fn resolved(&self, at_span: Span) -> Resolved<'a> {
        match self.fn_def {
            Some(def) => Resolved::Fn { def, owner: None, at_span },
            None => Resolved::Local {
                name: self.name.to_string(),
                mutable: self.mutable,
                def_span: self.span.clone(),
                ty: self.ty.clone(),
                borrow: self.written_ty.clone(),
                at_span,
            },
        }
    }
}

impl Resolved<'_> {
    /// Where the thing itself is defined, by its name.
    pub fn definition(&self, analysis: &Analysis) -> Option<Span> {
        let sources = &analysis.sources;
        let named = |span: &Span, name: &str| find_name_span(sources, span, name);

        // The code of a crate isn't here. The `use` of a thing stands for it, or the first place
        // that names it in full.
        if let Some(name) = self.name_in_crate() {
            let is_it = |t: &UseTarget| matches!(t, UseTarget::Item(full) if full == name);

            if let Some((used, _)) = analysis.use_targets.iter().find(|(_, target)| is_it(target)) {
                return Some(named(used, name));
            }

            let asked = match self {
                Resolved::Fn { def, .. } => &def.span,
                Resolved::Struct { def, .. } => &def.span,
                Resolved::Enum { def, .. } => &def.span,
                Resolved::Trait { def, .. } => &def.span,
                Resolved::TypeAlias { def, .. } => &def.span,
                _ => return None,
            };
            let written = sources.text(asked).find(name).filter(|_| name.starts_with("Rust."))?;
            let end = asked.start + written + name.len();
            return Some(end - short_name(name).len()..end);
        }

        Some(match self {
            Resolved::Fn { def, .. } => named(&def.span, &def.name),
            Resolved::Local { def_span, .. } | Resolved::TypeParam { def_span, .. } => def_span.clone(),
            Resolved::Const { name, def_span, .. } => named(def_span, name),
            Resolved::Struct { def, .. } => named(&def.span, &def.name),
            Resolved::Enum { def, .. } => named(&def.span, &def.name),
            Resolved::Trait { def, .. } => named(&def.span, &def.name),
            Resolved::TypeAlias { def, .. } => named(&def.span, &def.name),
            Resolved::Field { of, field_name, .. } => of.place(sources, field_name).unwrap_or_else(|| match of {
                Fields::Struct(def) => named(&def.span, &def.name),
                Fields::Variant(def, _) => named(&def.span, &def.name),
            }),
            Resolved::Variant { enum_def, variant, .. } => find_variant_span(sources, &enum_def.span, &variant.name)
                .unwrap_or_else(|| named(&enum_def.span, &enum_def.name)),
            Resolved::TraitVal { val, .. } => named(&val.span, &val.name),
            Resolved::BuiltinMethod { std_def, .. } => {
                let (def, _) = std_def.as_ref()?;
                named(&def.span, &def.name)
            }
            Resolved::Module { target_span, .. } | Resolved::InterfaceJump { target_span, .. } => target_span.clone(),
            Resolved::Both { local, .. } => local.definition(analysis)?,
            Resolved::Language { .. } | Resolved::Cursor { .. } => return None,
        })
    }

    /// The name of something that a Rust crate defines.
    pub fn name_in_crate(&self) -> Option<&str> {
        let name = match self {
            Resolved::Fn { def, .. } if is_foreign(def) => return Some(&def.name),
            Resolved::Struct { def, .. } => &def.name,
            Resolved::Enum { def, .. } => &def.name,
            Resolved::Trait { def, .. } => &def.name,
            Resolved::TypeAlias { def, .. } => &def.name,
            Resolved::Field { of, field_name, .. } if of.name_of_type().starts_with("Rust.") => {
                return Some(field_name);
            }
            Resolved::Variant { enum_def, variant, .. } if enum_def.name.starts_with("Rust.") => {
                return Some(&variant.name);
            }
            _ => return None,
        };

        name.starts_with("Rust.").then_some(name)
    }
}

/// `{ total }` or `{ mut total }`: is this value or pattern also the name of a field?
fn is_shorthand(sources: &Sources, field: &str, span: &Span) -> bool {
    let written = sources.text(span);
    let is_it = written == field || written.strip_prefix("mut ").is_some_and(|name| name.trim() == field);
    is_it && !before_value(sources, span).ends_with(':')
}

/// The text before the value of a field, without the brackets of `total: (total)`.
fn before_value<'a>(sources: &'a Sources, span: &Span) -> &'a str {
    sources.whole()[..span.start].trim_end_matches(|c: char| c.is_whitespace() || c == '(' || c == '&')
}

fn cursor<'a>(place: Place, locals: &[Vec<LocalEntry<'a>>]) -> Option<Resolved<'a>> {
    let locals = locals.iter().rev().flat_map(|s| s.iter().rev()).cloned().collect();
    Some(Resolved::Cursor { place, locals })
}

fn field_of<'a>(of: Option<Fields<'a>>, name: &str, at_span: &Span) -> Option<Resolved<'a>> {
    let of = of?;
    let (field_name, field_ty) = of.all().iter().find(|f| f.0 == name).map(|f| (&f.0, &f.1))?;
    Some(Resolved::Field { of, field_name, field_ty, instantiated: None, at_span: at_span.clone() })
}

/// What has the fields in `{ … }` at this place, after the name of a variant or a struct.
fn with_fields<'a>(analysis: &Analysis, idx: &SymbolIndex<'a>, at: &Span, name: &str) -> Option<Fields<'a>> {
    let of_enum = analysis.variants.get(at).and_then(|of| idx.enums.get(of.as_str()).copied());
    let variant = of_enum.and_then(|def| Some((def, def.variants.iter().find(|v| v.name == short_name(name))?)));
    variant.map(|(def, v)| Fields::Variant(def, v)).or_else(|| idx.find_struct(name).map(Fields::Struct))
}

/// The type of `ages[name]`, where `ages` can be `of_town[town]` too.
fn type_at<'a>(analysis: &'a Analysis, e: &Expr) -> Option<&'a Ty> {
    let ExprKind::Index(of, _) = &e.kind else { return expr_type(analysis, e) };

    match type_at(analysis, of) {
        Some(Ty::Con(name, parts)) if matches!(short_name(name), "Map" | "SortedMap") => parts.get(1),
        _ => expr_type(analysis, e),
    }
}

/// The cursor in the name of a field.
fn field_at_cursor<'a, 'n>(
    of: Option<Fields<'a>>,
    names: impl Iterator<Item = &'n String>,
    locals: &[Vec<LocalEntry<'a>>],
) -> Option<Resolved<'a>> {
    let variant = if let Some(Fields::Variant(_, v)) = of { Some(v.name.clone()) } else { None };
    let others = names.filter(|name| !is_cursor(name)).cloned().collect();
    cursor(Place::FieldOf(of.map_or("", Fields::name_of_type).to_string(), variant, others), locals)
}

fn both<'a>(field: Option<Resolved<'a>>, local: Option<Resolved<'a>>) -> Option<Resolved<'a>> {
    match (field, local) {
        (field, Some(local)) => Some(Resolved::Both { field: field.map(Box::new), local: Box::new(local) }),
        (field, None) => field,
    }
}

/// `.…` where a value of this type is expected.
fn variant_of(e: &Expr, ty: Option<&Ty>) -> Option<Place> {
    let ExprKind::Variant(name) = &e.kind else { return None };

    is_cursor(name).then(|| {
        Place::Variant(match ty {
            Some(Ty::Con(name, _)) => Some(name.clone()),
            _ => None,
        })
    })
}

/// What a crate brings in has the place of the word that asked for it, and isn't written there.
fn is_from_crate(item: &Stmt) -> bool {
    let is_foreign_fns = |item: &Stmt| matches!(item, Stmt::Fns { fns, .. } if fns.iter().any(is_foreign));

    match item {
        Stmt::Impl(imp) => imp.items.iter().any(is_foreign_fns),
        Stmt::Struct(StructDef { name, .. })
        | Stmt::Enum(EnumDef { name, .. })
        | Stmt::Trait(TraitDef { name, .. })
        | Stmt::Type(TypeItem { name, .. }) => name.starts_with("Rust."),
        item => is_foreign_fns(item),
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_top_item<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    scope: Option<&ModuleScope>,
    file_range: &Span,
    file_text: &str,
    offset: usize,
    global: usize,
    item: &'a Stmt,
    locals: &mut Vec<Vec<LocalEntry<'a>>>,
) -> Option<Resolved<'a>> {
    match item {
        Stmt::Fns { fns, .. } => {
            for f in fns {
                if span_in_file(&f.span, file_range) && contains(&f.span, global) {
                    return walk_fn(analysis, idx, scope, file_range, file_text, offset, global, f, None, None, locals);
                }
            }

            None
        }
        Stmt::Impl(imp) => {
            if !span_in_file(&imp.span, file_range) || !contains(&imp.span, global) {
                return None;
            }

            let owner = nozomi_compiler::ast::type_last_name(&imp.ty);
            let owner_ref = owner.as_deref().map(|o| idx.owner_key(o)).filter(|o| !o.is_empty());

            for member in &imp.items {
                if let Stmt::Fns { fns, .. } = member {
                    for f in fns {
                        if contains(&f.span, global) {
                            return walk_fn(
                                analysis,
                                idx,
                                scope,
                                file_range,
                                file_text,
                                offset,
                                global,
                                f,
                                owner_ref
                                    .or(owner.as_deref().and_then(|o| idx.structs.get(o).map(|s| s.name.as_str()))),
                                Some(&imp.ty),
                                locals,
                            );
                        }
                    }
                }
            }

            resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset)
        }
        Stmt::Struct(s) if span_in_file(&s.span, file_range) && contains(&s.span, global) => {
            let name_span = find_name_span(&analysis.sources, &s.span, &s.name);

            if contains(&name_span, global) {
                return Some(Resolved::Struct { def: s, at_span: name_span });
            }

            for (fname, fty) in &s.fields {
                if let Some(fspan) = find_field_span(&analysis.sources, &s.span, fname) {
                    if contains(&fspan, global) {
                        return Some(Resolved::Field {
                            of: Fields::Struct(s),
                            field_name: fname.as_str(),
                            field_ty: fty,
                            instantiated: None,
                            at_span: fspan,
                        });
                    }
                }
            }

            resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset)
        }
        Stmt::Enum(e) if span_in_file(&e.span, file_range) && contains(&e.span, global) => {
            let name_span = find_name_span(&analysis.sources, &e.span, &e.name);

            if contains(&name_span, global) {
                return Some(Resolved::Enum { def: e, at_span: name_span });
            }

            for v in &e.variants {
                if let Some(vspan) = find_variant_span(&analysis.sources, &e.span, &v.name) {
                    if contains(&vspan, global) {
                        return Some(Resolved::Variant { enum_def: e, variant: v, at_span: vspan });
                    }
                }

                let of = Fields::Variant(e, v);

                for (name, _) in of.all() {
                    if let Some(at) = of.place(&analysis.sources, name).filter(|at| contains(at, global)) {
                        return field_of(Some(of), name, &at);
                    }
                }
            }

            resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset)
        }
        Stmt::Trait(t) => {
            // An interface may have the trait, and the code the defaults.
            let defaults = t.items.iter().flat_map(|i| if let Stmt::Fns { fns, .. } = i { &fns[..] } else { &[] });

            if let Some(f) = defaults.into_iter().find(|f| contains(&f.span, global)) {
                return walk_fn(analysis, idx, scope, file_range, file_text, offset, global, f, None, None, locals);
            }

            if !contains(&t.span, global) {
                return None;
            }

            let name_span = find_name_span(&analysis.sources, &t.span, &t.name);

            if contains(&name_span, global) {
                return Some(Resolved::Trait { def: t, at_span: name_span });
            }

            let vals = t.items.iter().filter_map(|i| if let Stmt::Val(v) = i { Some(v) } else { None });

            if let Some(val) = vals.into_iter().find(|v| contains(&v.span, global)) {
                let at_span = find_name_span(&analysis.sources, &val.span, &val.name);

                if contains(&at_span, global) {
                    return Some(Resolved::TraitVal { val, at_span });
                }
            }

            resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset)
        }
        Stmt::Type(t) if span_in_file(&t.span, file_range) && contains(&t.span, global) => {
            let name_span = find_name_span(&analysis.sources, &t.span, &t.name);

            if contains(&name_span, global) {
                return Some(Resolved::TypeAlias { def: t, at_span: name_span });
            }

            resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset)
        }
        Stmt::Const { name, ty, value, span } if span_in_file(span, file_range) && contains(span, global) => {
            if contains(&value.span, global) {
                return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, value, locals);
            }

            let name_span = find_name_span(&analysis.sources, span, name);

            if contains(&name_span, global) {
                return Some(Resolved::Const {
                    name: name.as_str(),
                    written_ty: ty.as_ref(),
                    value,
                    def_span: name_span.clone(),
                    at_span: name_span,
                });
            }

            resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset)
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_fn<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    scope: Option<&ModuleScope>,
    file_range: &Span,
    file_text: &str,
    offset: usize,
    global: usize,
    f: &'a FnDef,
    owner: Option<&'a str>,
    owner_ast_ty: Option<&'a Type>,
    locals: &mut Vec<Vec<LocalEntry<'a>>>,
) -> Option<Resolved<'a>> {
    let fn_ty = analysis.fn_types.get(&f.span);

    let self_ty = match fn_ty {
        Some(Ty::Fn(ps, _)) if f.receiver.is_some() && !ps.is_empty() => Some(ps[0].ty.clone()),
        _ => analysis.self_types.get(&f.span).cloned().or_else(|| owner.map(|o| Ty::Con(o.to_string(), vec![]))),
    };

    // Header area before body. A function of C is only a header.
    if f.is_c || global < f.body.span.start {
        let name_span = find_name_span(&analysis.sources, &f.span, &f.name);

        if contains(&name_span, global) {
            return Some(Resolved::Fn { def: f, owner, at_span: name_span });
        }

        for p in f.params.iter().filter(|_| !f.is_c) {
            if let Some(d) = &p.default {
                if contains(&d.span, global) {
                    return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, d, locals);
                }
            }

            if contains(&p.pat.span, global) {
                let borrow = p.ty.as_ref().or_else(|| analysis.borrows.get(&p.pat.span.start));

                if let Some(res) = resolve_pat_at(analysis, idx, &p.pat, borrow.map(Cow::Borrowed), global) {
                    return Some(res);
                }
            }
        }

        return resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset);
    }

    // Body with parameters in scope
    let mut fn_scope = Vec::new();

    if f.receiver.is_some() {
        fn_scope.push(LocalEntry {
            name: "self",
            mutable: f.receiver == Some(Receiver::RefMut),
            span: find_self_span(&analysis.sources, &f.span),
            ty: self_ty,
            written_ty: owner_ast_ty.map(Cow::Borrowed),
            fn_def: None,
        });
    }

    for p in &f.params {
        let borrow = p.ty.as_ref().or_else(|| analysis.borrows.get(&p.pat.span.start));
        bind_pat(analysis, &p.pat, borrow.map(Cow::Borrowed), &mut fn_scope);
    }

    locals.push(fn_scope);
    let res = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, &f.body, locals);
    locals.pop();
    res
}

#[allow(clippy::too_many_arguments)]
fn walk_stmts<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    scope: Option<&ModuleScope>,
    file_range: &Span,
    file_text: &str,
    offset: usize,
    global: usize,
    stmts: &'a [Stmt],
    locals: &mut Vec<Vec<LocalEntry<'a>>>,
) -> Option<Resolved<'a>> {
    locals.push(Vec::new());
    let mut found = None;
    let mut passed = 0;

    for s in stmts {
        match s {
            Stmt::Let { pat, ty, value, else_, span } => {
                if contains(&value.span, global) {
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, value, locals);
                    break;
                }

                if let Some(el) = else_ {
                    if contains(&el.span, global) {
                        found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, el, locals);
                        break;
                    }
                }

                let written = match ty {
                    Some(ty) => Some(Cow::Borrowed(ty)),
                    None => borrows_of(analysis, value, pat.span.start),
                };
                let borrow = written.or_else(|| borrows_of_value(value, locals));

                if contains(&pat.span, global) {
                    found = resolve_pat_at(analysis, idx, pat, borrow, global);
                    break;
                }

                if contains(span, global) {
                    found = resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset);
                    break;
                }

                bind_pat(analysis, pat, borrow, locals.last_mut().unwrap());
            }
            Stmt::Fns { fns, .. } => {
                for f in fns {
                    let name_span = find_name_span(&analysis.sources, &f.span, &f.name);
                    locals.last_mut().unwrap().push(LocalEntry {
                        name: f.name.as_str(),
                        mutable: false,
                        span: name_span,
                        ty: analysis.fn_types.get(&f.span).cloned(),
                        written_ty: None,
                        fn_def: Some(f),
                    });
                }

                for f in fns {
                    if contains(&f.span, global) {
                        found =
                            walk_fn(analysis, idx, scope, file_range, file_text, offset, global, f, None, None, locals);
                        break;
                    }
                }

                if found.is_some() {
                    break;
                }
            }
            Stmt::Const { name, ty, value, span } => {
                if contains(&value.span, global) {
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, value, locals);
                    break;
                }

                let name_span = find_name_span(&analysis.sources, span, name);

                if contains(&name_span, global) {
                    found = Some(Resolved::Const {
                        name: name.as_str(),
                        written_ty: ty.as_ref(),
                        value,
                        def_span: name_span.clone(),
                        at_span: name_span,
                    });
                    break;
                }

                locals.last_mut().unwrap().push(LocalEntry {
                    name: name.as_str(),
                    mutable: false,
                    span: name_span,
                    ty: expr_type(analysis, value).cloned(),
                    written_ty: ty.as_ref().map(Cow::Borrowed),
                    fn_def: None,
                });
            }
            Stmt::Assign { target, value, .. } => {
                if contains(&target.span, global) {
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, target, locals);
                    break;
                }

                if contains(&value.span, global) {
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, value, locals);
                    break;
                }
            }
            Stmt::For { pat, iter, body, .. } => {
                if contains(&iter.span, global) {
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, iter, locals);
                    break;
                }

                if contains(&pat.span, global) {
                    found = resolve_pat_at(analysis, idx, pat, None, global);
                    break;
                }

                if contains(&body.span, global) {
                    locals.push(Vec::new());
                    bind_pat(analysis, pat, None, locals.last_mut().unwrap());
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, body, locals);
                    locals.pop();
                    break;
                }
            }
            Stmt::While { cond, body, .. } => {
                if contains(&cond.span, global) {
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, cond, locals);
                    break;
                }

                if contains(&body.span, global) {
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, body, locals);
                    break;
                }
            }
            Stmt::Return { value, guard, .. } => {
                if let Some(v) = value {
                    if contains(&v.span, global) {
                        found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, v, locals);
                        break;
                    }
                }

                if let Some(g) = guard {
                    if contains(&g.span, global) {
                        found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, g, locals);
                        break;
                    }
                }
            }
            Stmt::Continue { guard, .. } | Stmt::Break { guard, .. } => {
                if let Some(g) = guard {
                    if contains(&g.span, global) {
                        found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, g, locals);
                        break;
                    }
                }
            }
            Stmt::Fail { value, guard, .. } => {
                if contains(&value.span, global) {
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, value, locals);
                    break;
                }

                if let Some(g) = guard {
                    if contains(&g.span, global) {
                        found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, g, locals);
                        break;
                    }
                }
            }
            Stmt::Expr(e) => {
                if contains(&e.span, global) {
                    found = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, e, locals);
                    break;
                }
            }
            _ => {}
        }

        passed += 1;
    }

    if passed == stmts.len() {
        found = cursor(Place::LostLine, locals);
    }

    locals.pop();
    found
}

#[allow(clippy::too_many_arguments)]
fn walk_expr<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    scope: Option<&ModuleScope>,
    file_range: &Span,
    file_text: &str,
    offset: usize,
    global: usize,
    e: &'a Expr,
    locals: &mut Vec<Vec<LocalEntry<'a>>>,
) -> Option<Resolved<'a>> {
    if !contains(&e.span, global) {
        return None;
    }

    match &e.kind {
        ExprKind::Name(name) if is_cursor(name) => cursor(Place::Name, locals),
        ExprKind::Name(name) if name.rsplit_once('.').is_some_and(|(_, last)| is_cursor(last)) => {
            cursor(Place::ItemOf(name.rsplit_once('.').unwrap().0.to_string()), locals)
        }
        ExprKind::Name(name) => {
            if let Some(entry) = lookup_local(locals, name) {
                if let Some(def) = entry.fn_def {
                    return Some(Resolved::Fn { def, owner: None, at_span: e.span.clone() });
                }

                // `_` has a name that the parser made up, and so has `(+)`.
                let written = if is_made_up(name) { analysis.sources.text(&e.span) } else { name };

                if is_made_up(name) && written != "_" {
                    return None;
                }

                return Some(Resolved::Local {
                    name: written.to_string(),
                    mutable: entry.mutable,
                    def_span: entry.span.clone(),
                    ty: expr_type(analysis, e).cloned().or_else(|| entry.ty.clone()),
                    borrow: entry.written_ty.clone(),
                    at_span: e.span.clone(),
                });
            }

            // If source text is `Module.item` and cursor is on `Module`, jump to the module!
            let raw = analysis.sources.text(&e.span);

            if let Some(dot) = raw.rfind('.') {
                if global < e.span.start + dot {
                    let mod_part = &raw[..dot];

                    if let Some(res) = resolve_module_name(analysis, scope, mod_part, e.span.start..e.span.start + dot)
                    {
                        return Some(res);
                    }

                    // The parts of `Rust.ratatui.restore` before its last name are no code.
                    if name.starts_with("Rust.") {
                        return None;
                    }
                }
            }

            // Another name for a type, which the linker has replaced by the type.
            if !is_made_up(name) && raw.rsplit('.').next() != Some(short_name(name)) {
                return resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset);
            }

            idx.resolve_item(name, e.span.clone())
        }
        ExprKind::Field(base, member) => {
            // In the shorthand `.field`, the base stands where the field does: treat as member!
            let is_shorthand =
                matches!(&base.kind, ExprKind::Name(n) if is_made_up(n)) && analysis.sources.text(&base.span) == member;
            let by_trait = member_by_trait(&analysis.sources, e, base, member);
            // `kettles.map Heat.level` has no kettle to look at.
            let is_fun = by_trait.is_some() && base.span == e.span;

            if !is_shorthand && !is_fun && global < base.span.end && contains(&base.span, global) {
                return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, base, locals);
            }

            if is_cursor(member) {
                return match (&base.kind, expr_type(analysis, base)) {
                    (ExprKind::Name(tn), _) if !is_made_up(tn) && lookup_local(locals, tn).is_none() => {
                        let of_impl = if tn == "Self" { self_type(analysis, e.span.start) } else { None };
                        let tn = of_impl.as_ref().unwrap_or(tn);
                        let of_const = idx.consts.get(tn.as_str()).and_then(|c| expr_type(analysis, c.2));
                        // `let orders () = …` gives a value.
                        let is_call = idx.free_fns.get(tn.as_str()).is_some_and(|f| f.unit_param);
                        let of_value = of_const.or_else(|| expr_type(analysis, base).filter(|_| is_call));
                        let place = of_value.map_or(Place::ItemOf(tn.clone()), |t| Place::MemberOf(t.clone()));
                        cursor(place, locals)
                    }
                    // Only a change can use `ages[name]` as it is, so the line isn't right yet.
                    (ExprKind::Index(..), _) => cursor(Place::MemberOf(type_at(analysis, base)?.clone()), locals),
                    (_, Some(t)) => cursor(Place::MemberOf(t.clone()), locals),
                    _ => None,
                };
            }

            // On the `Heat` of `Heat.level kettle`.
            if by_trait.as_ref().is_some_and(|span| global < span.start) {
                return resolve_word_in_scope(analysis, idx, scope, file_range, file_text, offset);
            }

            let member = analysis.versions.get(&e.span).unwrap_or(member);
            let member_span = if is_shorthand {
                e.span.clone()
            } else if let Some(span) = by_trait {
                span
            } else {
                let tail = base.span.end.min(e.span.end)..e.span.end;
                let s = analysis.sources.text(&tail);
                let skip = s.find(|c: char| c.is_alphanumeric() || c == '_').unwrap_or(0);
                (tail.start + skip)..tail.end
            };

            // Static/associated access: `Type.member` (e.g. `Vector.new`, `Vector.push`, `Set.new`, `Status.Pending`)
            if let ExprKind::Name(tn) = &base.kind {
                if lookup_local(locals, tn).is_none() {
                    let of_impl = if tn == "Self" { self_type(analysis, e.span.start) } else { None };
                    let tn = of_impl.as_ref().unwrap_or(tn);

                    if let Some(res) = resolve_member_on_type(idx, tn, member, true, member_span.clone(), None) {
                        return Some(res);
                    }

                    // `T.default`
                    let of_traits = idx.trait_methods(traits_of(analysis, tn, e.span.start));

                    if let Some(val) = of_traits.into_iter().find(|v| v.name == *member) {
                        return Some(Resolved::TraitVal { val, at_span: member_span });
                    }
                }
            }

            // Value receiver: `xs.push`, `order.total`
            if let Some(bty) = expr_type(analysis, base) {
                if let Some(res) = resolve_member_on_ty(analysis, idx, bty, member, member_span.clone(), e) {
                    return Some(res);
                }
            }

            None
        }
        ExprKind::Variant(vname) if is_cursor(vname) => cursor(Place::Variant(None), locals),
        ExprKind::Variant(vname) => {
            let enum_name =
                analysis.variants.get(&e.span).map(String::as_str).or_else(|| match expr_type(analysis, e) {
                    Some(Ty::Con(n, _)) => Some(n.as_str()),
                    Some(Ty::Fn(_, ret)) => match ret.as_ref() {
                        Ty::Con(n, _) => Some(n.as_str()),
                        _ => None,
                    },
                    _ => None,
                });
            let enum_def = enum_name.and_then(|n| idx.enums.get(n).copied())?;
            let variant = enum_def.variants.iter().find(|v| v.name == *vname)?;
            Some(Resolved::Variant { enum_def, variant, at_span: e.span.clone() })
        }
        ExprKind::Call(f, args) => {
            let label = |name: &str, at: Span| {
                let last = f.span.end - 1;
                let offset = last - file_range.start;
                let callee =
                    walk_expr(analysis, idx, scope, file_range, file_text, offset, last, f, &mut locals.clone())?;
                param_of(analysis, &callee, name, at)
            };

            for (i, a) in args.iter().enumerate() {
                if contains(&a.value.span, global) {
                    // `~port` is short for `~port:port`.
                    if let Some(name) = a.label.as_ref().filter(|l| analysis.sources.text(&a.value.span) == **l) {
                        if analysis.sources.whole()[..a.value.span.start].ends_with('~') {
                            let label = label(name, a.value.span.clone());
                            let local = walk_expr(
                                analysis, idx, scope, file_range, file_text, offset, global, &a.value, locals,
                            );
                            return both(label, local);
                        }
                    }

                    let expected = match expr_type(analysis, f) {
                        Some(Ty::Fn(ps, _)) => ps.get(i).map(|p| &p.ty),
                        _ => None,
                    };

                    if let Some(place) = variant_of(&a.value, expected) {
                        return cursor(place, locals);
                    }

                    return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, &a.value, locals);
                }
            }

            if let Some((word, at)) = label_at(file_text, offset) {
                if args.iter().any(|a| a.label.as_deref() == Some(word)) {
                    return label(word, file_range.start + at.start..file_range.start + at.end);
                }
            }

            walk_expr(analysis, idx, scope, file_range, file_text, offset, global, f, locals)
        }
        ExprKind::Binary(_, a, b) if matches!(&b.kind, ExprKind::Variant(n) if is_cursor(n)) => {
            cursor(variant_of(b, expr_type(analysis, a))?, locals)
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            walk_expr(analysis, idx, scope, file_range, file_text, offset, global, a, locals)
                .or_else(|| walk_expr(analysis, idx, scope, file_range, file_text, offset, global, b, locals))
        }
        ExprKind::Range { start, end, .. } => {
            walk_expr(analysis, idx, scope, file_range, file_text, offset, global, start, locals)
                .or_else(|| walk_expr(analysis, idx, scope, file_range, file_text, offset, global, end, locals))
        }
        ExprKind::Unary(_, a)
        | ExprKind::Ref { expr: a, .. }
        | ExprKind::Move(a)
        | ExprKind::Dyn(a)
        | ExprKind::Unsafe(a)
        | ExprKind::Exit(a)
        | ExprKind::Await(a) => walk_expr(analysis, idx, scope, file_range, file_text, offset, global, a, locals),
        ExprKind::Tuple(xs) | ExprKind::Array(xs) => {
            xs.iter().find_map(|x| walk_expr(analysis, idx, scope, file_range, file_text, offset, global, x, locals))
        }
        ExprKind::Str(parts) | ExprKind::Tagged { parts, .. } => parts.iter().find_map(|p| match p {
            StrPart::Hole { expr, .. } => {
                walk_expr(analysis, idx, scope, file_range, file_text, offset, global, expr, locals)
            }
            StrPart::Text(_) => None,
        }),
        ExprKind::Struct { name, fields } => {
            let full = match expr_type(analysis, e) {
                // `Shape.Box { … }` is `.Box` of `Shape` by now.
                _ if name[0].starts_with('.') => name[0].clone(),
                Some(Ty::Con(of, _)) if name.last().is_some_and(|n| n == "Self") => of.clone(),
                _ => name.join("."),
            };

            // `.‸ { from, to }`
            if is_cursor(name[0].trim_start_matches('.')) && global < fields.first()?.1.span.start {
                return cursor(Place::Variant(name.get(1).filter(|of| *of != "Self").cloned()), locals);
            }

            let def = with_fields(analysis, idx, &e.span, &full);

            for (fname, val) in fields {
                if contains(&val.span, global) {
                    if is_cursor(fname) {
                        return field_at_cursor(def, fields.iter().map(|f| &f.0), locals);
                    }

                    if is_shorthand(&analysis.sources, fname, &val.span) {
                        let field = field_of(def, fname, &val.span);
                        let local = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, val, locals);
                        return both(field, local);
                    }

                    if matches!(&val.kind, ExprKind::Variant(n) if is_cursor(n)) {
                        let ty = def.and_then(|d| d.all().iter().find(|f| f.0 == *fname)).map(|f| &f.1);
                        return cursor(Place::Variant(ty.and_then(nozomi_compiler::ast::type_last_name)), locals);
                    }

                    return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, val, locals);
                }
            }

            if fields.iter().any(|f| is_cursor(&f.0)) {
                return field_at_cursor(def, fields.iter().map(|f| &f.0), locals);
            }

            if let Some((word, word_span)) = word_at(file_text, offset) {
                let at_span = file_range.start + word_span.start..file_range.start + word_span.end;

                if let Some(field) = field_of(def, word, &at_span) {
                    return Some(field);
                }

                let of = analysis.variants.get(&e.span).and_then(|of| idx.enums.get(of.as_str()));

                if let Some(enum_def) = of.copied() {
                    let variant = enum_def.variants.iter().find(|v| v.name == word)?;
                    return Some(Resolved::Variant { enum_def, variant, at_span });
                }

                if let Some(def) = idx.find_struct(&full).filter(|def| word == short_name(&def.name)) {
                    return Some(Resolved::Struct { def, at_span });
                }
            }

            None
        }
        ExprKind::RecordUpdate { base, fields } => {
            let def = match expr_type(analysis, base) {
                Some(Ty::Con(of, _)) => idx.find_struct(of).map(Fields::Struct),
                _ => None,
            };

            for (fname, val) in fields {
                if contains(&val.span, global) {
                    if is_cursor(fname) {
                        return field_at_cursor(def, fields.iter().map(|f| &f.0), locals);
                    }

                    if is_shorthand(&analysis.sources, fname, &val.span) {
                        let field = field_of(def, fname, &val.span);
                        let local = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, val, locals);
                        return both(field, local);
                    }

                    return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, val, locals);
                }
            }

            if contains(&base.span, global) {
                return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, base, locals);
            }

            if fields.iter().any(|f| is_cursor(&f.0)) {
                return field_at_cursor(def, fields.iter().map(|f| &f.0), locals);
            }

            let (word, at) = word_at(file_text, offset)?;
            field_of(def, word, &(file_range.start + at.start..file_range.start + at.end))
        }
        ExprKind::Closure { params, types, body, .. } => {
            for (i, p) in params.iter().enumerate() {
                let is_short = matches!(&p.kind, PatKind::Bind { name, .. } if is_made_up(name));

                if !is_short && contains(&p.span, global) {
                    return resolve_pat_at(
                        analysis,
                        idx,
                        p,
                        types.get(i).and_then(|t| t.as_ref()).map(Cow::Borrowed),
                        global,
                    );
                }
            }

            locals.push(Vec::new());

            for (i, p) in params.iter().enumerate() {
                bind_pat(
                    analysis,
                    p,
                    types.get(i).and_then(|t| t.as_ref()).map(Cow::Borrowed),
                    locals.last_mut().unwrap(),
                );
            }

            let res = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, body, locals);
            locals.pop();
            res
        }
        ExprKind::Function(arms) => {
            walk_arms(analysis, idx, scope, file_range, file_text, offset, global, arms, locals)
        }
        ExprKind::If { cond, then, else_ } => {
            walk_expr(analysis, idx, scope, file_range, file_text, offset, global, cond, locals)
                .or_else(|| walk_expr(analysis, idx, scope, file_range, file_text, offset, global, then, locals))
                .or_else(|| {
                    else_.as_ref().and_then(|el| {
                        walk_expr(analysis, idx, scope, file_range, file_text, offset, global, el, locals)
                    })
                })
        }
        ExprKind::IfLet { pat, value, then, else_ } => {
            if contains(&value.span, global) {
                return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, value, locals);
            }

            if contains(&pat.span, global) {
                return resolve_pat_at(analysis, idx, pat, None, global);
            }

            if contains(&then.span, global) {
                locals.push(Vec::new());
                bind_pat(analysis, pat, None, locals.last_mut().unwrap());
                let res = walk_expr(analysis, idx, scope, file_range, file_text, offset, global, then, locals);
                locals.pop();
                return res;
            }

            else_
                .as_ref()
                .and_then(|el| walk_expr(analysis, idx, scope, file_range, file_text, offset, global, el, locals))
        }
        ExprKind::Match { scrutinee, arms } => {
            if contains(&scrutinee.span, global) {
                return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, scrutinee, locals);
            }

            walk_arms(analysis, idx, scope, file_range, file_text, offset, global, arms, locals)
        }
        ExprKind::Block(stmts) => {
            if let Some((events, arms)) = select_of(e, stmts) {
                if let Some(event) = events.into_iter().find(|event| contains(&event.span, global)) {
                    return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, event, locals);
                }

                let is_here = |arm: &&Arm| {
                    let guard = arm.guard.as_ref().map(|g| &g.span);
                    [Some(&arm.pat.span), guard, Some(&arm.body.span)]
                        .into_iter()
                        .flatten()
                        .any(|s| contains(s, global))
                };
                return match arms.into_iter().find(is_here) {
                    Some(arm) => {
                        let arm = std::slice::from_ref(arm);
                        walk_arms(analysis, idx, scope, file_range, file_text, offset, global, arm, locals)
                    }
                    None => cursor(Place::LostLine, locals),
                };
            }

            walk_stmts(analysis, idx, scope, file_range, file_text, offset, global, stmts, locals)
        }
        ExprKind::Try { expr, label } => {
            if contains(&expr.span, global) {
                return walk_expr(analysis, idx, scope, file_range, file_text, offset, global, expr, locals);
            }

            match label {
                Some(TryLabel::Context(c) | TryLabel::Error(c)) => {
                    walk_expr(analysis, idx, scope, file_range, file_text, offset, global, c, locals)
                }
                Some(TryLabel::Variant { payload: Some(p), .. }) if contains(&p.span, global) => {
                    walk_expr(analysis, idx, scope, file_range, file_text, offset, global, p, locals)
                }
                Some(TryLabel::Variant { name, .. }) if is_cursor(name) => cursor(Place::Variant(None), locals),
                Some(TryLabel::Variant { name, .. }) => {
                    let (word, word_span) = word_at(file_text, offset)?;
                    let enum_def = *idx.enums.get(analysis.variants.get(&e.span)?.as_str())?;
                    let variant = enum_def.variants.iter().find(|v| v.name == *name && v.name == word)?;
                    let at_span = file_range.start + word_span.start..file_range.start + word_span.end;
                    Some(Resolved::Variant { enum_def, variant, at_span })
                }
                _ => None,
            }
        }
        ExprKind::Unit
        | ExprKind::Bool(_)
        | ExprKind::Int(..)
        | ExprKind::Float(..)
        | ExprKind::Char(_)
        | ExprKind::Bytes(_)
        | ExprKind::End
        | ExprKind::Todo => None,
    }
}

/// The events and the arms of a `select`, which the parser has made this block of. What it made up
/// has the place of all of it.
fn select_of<'a>(block: &'a Expr, stmts: &'a [Stmt]) -> Option<(Vec<&'a Expr>, Vec<&'a Arm>)> {
    let [Stmt::Let { value, span, .. }, Stmt::Expr(rest)] = stmts else { return None };
    let ExprKind::Await(wait) = &value.kind else { return None };

    if *span != block.span {
        return None;
    }

    let events = match &wait.kind {
        ExprKind::Call(_, args) if wait.span == block.span => args.iter().map(|a| &a.value).collect(),
        _ => vec![&**wait],
    };

    let mut arms = Vec::new();
    let mut results = vec![rest];

    while let Some(result) = results.pop() {
        match &result.kind {
            ExprKind::Match { arms: made_up, .. } if result.span == block.span => {
                results.extend(made_up.iter().map(|arm| &arm.body));
            }
            ExprKind::Match { arms: written, .. } => arms.extend(written),
            _ => {}
        }
    }

    Some((events, arms))
}

#[allow(clippy::too_many_arguments)]
fn walk_arms<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    scope: Option<&ModuleScope>,
    file_range: &Span,
    file_text: &str,
    offset: usize,
    global: usize,
    arms: &'a [Arm],
    locals: &mut Vec<Vec<LocalEntry<'a>>>,
) -> Option<Resolved<'a>> {
    for arm in arms {
        if contains(&arm.pat.span, global) {
            return resolve_pat_at(analysis, idx, &arm.pat, None, global);
        }

        let in_guard = arm.guard.as_ref().is_some_and(|g| contains(&g.span, global));
        let in_body = contains(&arm.body.span, global);

        if in_guard || in_body {
            locals.push(Vec::new());
            bind_pat(analysis, &arm.pat, None, locals.last_mut().unwrap());

            let res = if in_guard {
                walk_expr(
                    analysis,
                    idx,
                    scope,
                    file_range,
                    file_text,
                    offset,
                    global,
                    arm.guard.as_ref().unwrap(),
                    locals,
                )
            } else {
                walk_expr(analysis, idx, scope, file_range, file_text, offset, global, &arm.body, locals)
            };

            locals.pop();
            return res;
        }
    }

    None
}

/// What `Self` is at a place in an `impl`.
pub fn self_type(analysis: &Analysis, at: usize) -> Option<String> {
    analysis.file.items.iter().find_map(|item| match item {
        Stmt::Impl(imp) if contains(&imp.span, at) && !is_from_crate(item) => {
            nozomi_compiler::ast::type_last_name(&imp.ty)
        }
        _ => None,
    })
}

/// The traits of a type parameter at a place, or of the `Self` in a trait.
fn traits_of(analysis: &Analysis, param: &str, at: usize) -> Vec<String> {
    let mut found = Vec::new();

    for item in &analysis.file.items {
        if let (Stmt::Trait(t), "Self") = (item, param) {
            found.extend(contains(&t.span, at).then(|| t.name.clone()));
        }

        let (bounds, items) = match item {
            Stmt::Fns { .. } => (&[][..], std::slice::from_ref(item)),
            Stmt::Impl(imp) if contains(&imp.span, at) => (&imp.bounds[..], &imp.items[..]),
            Stmt::Trait(t) => (&[][..], &t.items[..]),
            _ => continue,
        };
        let fns = items.iter().filter_map(|i| if let Stmt::Fns { fns, .. } = i { Some(fns) } else { None });
        let Some(f) = fns.flatten().find(|f| contains(&f.span, at)) else { continue };
        let bounds = bounds.iter().chain(&f.bounds).filter(|b| b.param == param);
        found.extend(bounds.flat_map(|b| b.traits.clone()));

        if let (Stmt::Trait(t), "Self") = (item, param) {
            found.push(t.name.clone());
        }
    }

    found
}

/// The label at a place: the `port` of `~port:80`.
fn label_at(text: &str, offset: usize) -> Option<(&str, Span)> {
    word_at(text, offset).filter(|(_, at)| text[..at.start].ends_with('~'))
}

/// The parameter with a label, of the function that is called.
fn param_of<'a>(analysis: &Analysis, callee: &Resolved<'a>, label: &str, at_span: Span) -> Option<Resolved<'a>> {
    let Resolved::Fn { def, .. } = callee else { return None };
    let param = def.params.iter().find(|p| p.label.as_deref() == Some(label))?;
    let mut found = Vec::new();
    bind_pat(analysis, &param.pat, param.ty.as_ref().map(Cow::Borrowed), &mut found);
    found.first().map(|p| p.resolved(at_span))
}

fn resolve_member_on_ty<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    bty: &Ty,
    member: &str,
    member_span: Span,
    expr: &'a Expr,
) -> Option<Resolved<'a>> {
    match bty {
        Ty::Con(tn, _) => {
            let ty = expr_type(analysis, expr).cloned();
            resolve_member_on_type(idx, tn, member, false, member_span.clone(), ty).or_else(|| {
                let behind = behind(idx, bty)?;
                resolve_member_on_ty(analysis, idx, &behind, member, member_span, expr)
            })
        }
        Ty::Param(p) => {
            for v in idx.bound_methods(analysis, *p) {
                if v.name == member {
                    return Some(Resolved::TraitVal { val: v, at_span: member_span });
                }
            }

            None
        }
        _ => None,
    }
}

/// What `Deref` leads to: an `Rc<Order>` has the fields and methods of an `Order` too.
pub fn behind(idx: &SymbolIndex, t: &Ty) -> Option<Ty> {
    let Ty::Con(of, args) = t else { return None };

    idx.derefs.get(of)?.iter().find_map(|(from, to)| {
        let Type::Path { args: written, .. } = from else { return None };
        let mut given = HashMap::new();

        for (written, arg) in written.iter().zip(args) {
            match written {
                Type::Path { segments, args } if args.is_empty() && !idx.is_type(&segments.join(".")) => {
                    given.insert(segments.join("."), arg.clone());
                }
                _ if idx.type_of(written, &given).as_ref() == Some(arg) => {}
                _ => return None,
            }
        }

        idx.type_of(to, &given)
    })
}

pub fn resolve_member_on_type<'a>(
    idx: &SymbolIndex<'a>,
    tn: &str,
    member: &str,
    is_static: bool,
    member_span: Span,
    instantiated: Option<Ty>,
) -> Option<Resolved<'a>> {
    // 1. Struct field
    if !is_static {
        if let Some(struct_def) = idx.structs.get(tn) {
            if let Some((fname, fty)) = struct_def.fields.iter().find(|(f, _)| f == member) {
                return Some(Resolved::Field {
                    of: Fields::Struct(struct_def),
                    field_name: fname.as_str(),
                    field_ty: fty,
                    instantiated,
                    at_span: member_span,
                });
            }
        }
    }

    // 2. Method on user/std/core type
    if let Some((def, owner)) = idx.find_method(tn, member) {
        if let Some(sig) = builtin_signature(tn, member, is_static) {
            return Some(Resolved::BuiltinMethod {
                name: member.to_string(),
                sig,
                is_static,
                std_def: Some((def, owner)),
                of: tn.to_string(),
                at_span: member_span,
            });
        }

        return Some(Resolved::Fn { def, owner: (!owner.is_empty()).then_some(owner), at_span: member_span });
    }

    if let Some(val) = idx.methods_from_traits(tn).into_iter().find(|v| v.name == member) {
        return Some(Resolved::TraitVal { val, at_span: member_span });
    }

    // 3. Enum variant (`Status.Pending`)
    if is_static {
        if let Some(enum_def) = idx.enums.get(tn) {
            if let Some(variant) = enum_def.variants.iter().find(|v| v.name == member) {
                return Some(Resolved::Variant { enum_def, variant, at_span: member_span });
            }
        }
    }

    // 4. Built-in method/static without an in-memory .nz body (e.g. `Vector.map`)
    if let Some(sig) = builtin_signature(tn, member, is_static) {
        return Some(Resolved::BuiltinMethod {
            name: member.to_string(),
            sig,
            is_static,
            std_def: None,
            of: tn.to_string(),
            at_span: member_span,
        });
    }

    None
}

fn resolve_module_name<'a>(
    analysis: &'a Analysis,
    scope: Option<&ModuleScope>,
    mod_name: &str,
    at_span: Span,
) -> Option<Resolved<'a>> {
    if let Some(scope) = scope {
        if let Some(target_span) = scope.mods.get(mod_name) {
            return Some(Resolved::Module { name: mod_name.to_string(), target_span: target_span.clone(), at_span });
        }

        if let Some(UseTarget::Module(target_span)) = scope.uses.get(mod_name) {
            return Some(Resolved::Module { name: mod_name.to_string(), target_span: target_span.clone(), at_span });
        }
    }

    // Match loaded std or workspace modules by name (e.g. `Json` -> `std/json.nz`).
    for m in &analysis.module_scopes {
        if m.name == mod_name || short_name(&m.name) == mod_name {
            return Some(Resolved::Module {
                name: mod_name.to_string(),
                target_span: m.range.start..m.range.start,
                at_span,
            });
        }
    }

    None
}

pub fn type_among<'a>(items: &'a [Stmt], name: &str) -> Option<&'a TypeItem> {
    items.iter().find_map(|item| match item {
        Stmt::Type(def) if def.name == name => Some(def),
        _ => None,
    })
}

/// The types that the traits of `Self` or of a type parameter leave open, as in `C.Item`.
pub fn types_of<'a>(analysis: &'a Analysis, idx: &SymbolIndex<'a>, of: &str, at: usize) -> Vec<&'a TypeItem> {
    let items = idx.with_supers(traits_of(analysis, of, at)).into_iter().flat_map(|def| &def.items);
    items.filter_map(|item| if let Stmt::Type(def) = item { Some(def) } else { None }).collect()
}

/// Is it the type parameter `I: Iterator`, which has an `I.Item`?
pub fn has_items(analysis: &Analysis, of: &str, at: usize) -> bool {
    traits_of(analysis, of, at).iter().any(|tr| tr == "Iterator")
}

/// What the traits of a type parameter ask for, as in `T.name`.
pub fn vals_of_param<'a>(analysis: &'a Analysis, idx: &SymbolIndex<'a>, of: &str, at: usize) -> Vec<&'a ValDef> {
    idx.trait_methods(traits_of(analysis, of, at))
}

/// The `Item` of `Self.Item`, of `C.Item`, of `Container<Item = u32>` and of `type Item = u32` in an `impl`.
fn type_of_trait<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    scope: Option<&ModuleScope>,
    file_range: &Span,
    file_text: &str,
    word: &Span,
) -> Option<&'a TypeItem> {
    let name = &file_text[word.clone()];
    let place = file_range.start + word.start;
    let before = file_text[..word.start].trim_end();
    let around = analysis.file.items.iter().find_map(|item| match item {
        Stmt::Impl(ImplDef { items, span, .. }) | Stmt::Trait(TraitDef { items, span, .. })
            if contains(span, place) =>
        {
            Some(items)
        }
        _ => None,
    });

    if before.ends_with("type") {
        return match around {
            Some(items) => type_among(items, name),
            None => type_in_interface(analysis, idx, scope, file_range, file_text, word),
        };
    }

    if let Some(before) = before.strip_suffix('.') {
        let of = before.rsplit(|c: char| !is_ident_char(c) && c != '.').next()?;
        let own = around.filter(|_| of == "Self").and_then(|items| type_among(items, name));
        return own.or_else(|| types_of(analysis, idx, of, place).into_iter().find(|def| def.name == name));
    }

    if before.ends_with(['<', ',']) && file_text[word.end..].trim_start().starts_with("= ") {
        let of = before.rfind('<').filter(|open| !before[*open..].contains('\n'))?;
        let of = resolve_word_in_scope(analysis, idx, scope, file_range, file_text, of.checked_sub(1)?)?;
        return if let Resolved::Trait { def, .. } = of { type_among(&def.items, name) } else { None };
    }

    None
}

/// The trait's `Key`, for `type Key = K` under `impl Store for Pairs<K>` in an interface.
fn type_in_interface<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    scope: Option<&ModuleScope>,
    file_range: &Span,
    file_text: &str,
    word: &Span,
) -> Option<&'a TypeItem> {
    let head = file_text[..word.start].lines().rev().find(|line| !line.starts_with([' ', '\n']) && !line.is_empty())?;
    let start = head.as_ptr() as usize - file_text.as_ptr() as usize;
    let end = head.strip_prefix("impl")?.find(" for ")? + "impl".len();
    let of = resolve_word_in_scope(analysis, idx, scope, file_range, file_text, start + end - 1)?;
    if let Resolved::Trait { def, .. } = of {
        type_among(&def.items, &file_text[word.clone()])
    } else {
        None
    }
}

/// Where the function, the type or the `impl` around this place declares its `T`.
fn type_param(sources: &Sources, item: &Stmt, name: &str, place: usize) -> Option<Span> {
    let is_here = |span: &Span| contains(span, place);

    let within = match item {
        Stmt::Impl(ImplDef { items, span, .. }) | Stmt::Trait(TraitDef { items, span, .. }) if is_here(span) => {
            items.iter().find_map(|item| type_param(sources, item, name, place))
        }
        _ => None,
    };

    let (span, is_it) = match item {
        Stmt::Fns { fns, .. } => {
            let f = fns.iter().find(|f| is_here(&f.span))?;
            (&f.span, f.generics.iter().any(|g| g == name))
        }
        Stmt::Struct(def) => (&def.span, def.generics.iter().any(|g| g == name)),
        Stmt::Enum(def) => (&def.span, def.generics.iter().any(|g| g == name)),
        Stmt::Type(def) => (&def.span, def.generics.iter().any(|g| g == name)),
        // `impl Pair<T>`
        Stmt::Impl(def) => (&def.span, name.len() == 1 || def.bounds.iter().any(|b| b.param == name)),
        _ => return within,
    };

    if within.is_some() || !is_it || !is_here(span) {
        return within;
    }

    let head = head_line(sources, span);
    let text = sources.text(&head);
    let tokens = lex(text).tokens;
    let words: Vec<&str> = tokens.iter().map(|t| &text[t.range.clone()]).collect();
    let first = words.windows(2).position(|w| ["<", ","].contains(&w[0]) && w[1] == name)? + 1;
    Some(head.start + tokens[first].range.start..head.start + tokens[first].range.end)
}

fn resolve_word_in_scope<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    scope: Option<&ModuleScope>,
    file_range: &Span,
    file_text: &str,
    offset: usize,
) -> Option<Resolved<'a>> {
    let (word, word_span) = word_at(file_text, offset)?;

    // A word in a comment or in the text of a string is not a name in the
    // program, however it is spelled: `// print` and `"print"` hover as
    // nothing. In a `#{…}` hole it is code again.
    let words = idx.words_of(file_range.start, file_text);

    if !is_code_word(&words, file_text, &word_span) {
        return None;
    }

    let before = file_text[..word_span.start].trim_end();

    // `type Id = distinct u64`: a word of the language only there.
    if word == "distinct" && before.ends_with('=') && before.lines().last().is_some_and(|l| l.starts_with("type ")) {
        return None;
    }

    let gspan = file_range.start + word_span.start..file_range.start + word_span.end;

    if word.starts_with(char::is_uppercase) {
        if let Some(def) = type_of_trait(analysis, idx, scope, file_range, file_text, &word_span) {
            return Some(Resolved::TypeAlias { def, at_span: gspan });
        }

        let mut items = analysis.file.items.iter().filter(|_| !file_text[..word_span.start].ends_with('.'));

        if let Some(def_span) = items.find_map(|item| type_param(&analysis.sources, item, word, gspan.start)) {
            return Some(Resolved::TypeParam { def_span, at_span: gspan });
        }
    }

    let after = file_text[word_span.end..].trim_start();

    // `to: …` names a field or a parameter.
    if after.starts_with(':') && !after.starts_with("::") {
        return None;
    }

    // The `std` and `process` of `Rust.std.process.id`. Its last name is a
    // thing of the crate, and resolves as itself below.
    if let Some(found) = rust_name(file_text, &word_span, file_range) {
        return Some(found);
    }

    // `Shapes.Circle`: only that module has it.
    if let Some(before) = file_text[..word_span.start].strip_suffix('.') {
        let of = before.rsplit(|c: char| !is_ident_char(c) && c != '.').next().unwrap_or("");
        let start = |span: &Span| analysis.module_scopes.iter().find(|m| m.range.start == span.start);

        let module = scope.and_then(|s| match s.uses.get(of) {
            Some(UseTarget::Module(span)) => start(span),
            _ => s.mods.get(of).and_then(start),
        });
        let module = module.map_or(of, |m| m.name.as_str());
        return idx.resolve_item(&format!("{module}.{word}"), gspan);
    }

    // Check module-local qualified name first (e.g. `Order.Status` inside `order.nz`).
    if let Some(scope) = scope {
        if !scope.name.is_empty() {
            let full = format!("{}.{word}", scope.name);

            if let Some(res) = idx.resolve_item(&full, gspan.clone()) {
                return Some(res);
            }
        }

        // `use Crate.Money` brings the type `Money.Money` too. In `Money.sum` it is the module.
        let of_its_module = |ts: &Span| {
            let module = &analysis.module_scopes.iter().find(|m| m.range.start == ts.start)?.name;
            let next = after.strip_prefix('.').and_then(|next| word_at(next, 0));
            let is_module = next.is_some_and(|(next, at)| idx.resolve_item(&format!("{module}.{next}"), at).is_some());
            (!is_module).then(|| idx.resolve_item(&format!("{module}.{word}"), gspan.clone()))?
        };

        if let Some(target) = scope.uses.get(word) {
            return match target {
                UseTarget::Module(ts) if of_its_module(ts).is_some() => of_its_module(ts),
                UseTarget::Module(ts) => {
                    Some(Resolved::Module { name: word.to_string(), target_span: ts.clone(), at_span: gspan })
                }
                UseTarget::Item(full) => idx.resolve_used(full, gspan),
                UseTarget::RustModule(full) => Some(crate_name(full, gspan)),
            };
        }

        if let Some(ts) = scope.mods.get(word) {
            if let Some(ty) = of_its_module(ts) {
                return Some(ty);
            }

            return Some(Resolved::Module { name: word.to_string(), target_span: ts.clone(), at_span: gspan });
        }
    }

    // Check `Main.<word>` or bare `<word>` (including `Vector`, `String`, `Map`). Other files
    // don't see what the first one has.
    let first = analysis.module_scopes.iter().find(|s| s.name.is_empty()).filter(|s| !s.range.contains(&gspan.start));
    let is_seen = |r: &Resolved| {
        let place = r.definition(analysis);
        !first.zip(place).is_some_and(|(first, place)| first.range.contains(&place.start))
    };

    let main_name = format!("Main.{word}");
    idx.resolve_item(&main_name, gspan.clone())
        .or_else(|| idx.resolve_item(word, gspan.clone()))
        .filter(is_seen)
        .or_else(|| resolve_module_name(analysis, scope, word, gspan.clone()))
        // Nothing of the program has this name, so it may be the language's.
        .or_else(|| language_name(&words, &word_span, word, gspan))
}

/// Is the word at `span` written as code: an identifier token of its own, or
/// inside the `#{…}` hole of a text? Not in a comment, not in the text of a
/// string, and not part of a larger token such as a lifetime.
fn is_code_word(words: &Lexed, text: &str, span: &Span) -> bool {
    let around = words.trivia.partition_point(|t| t.range.end <= span.start);

    if words.trivia.get(around).is_some_and(|t| t.kind.is_comment() && t.range.start < span.end) {
        return false;
    }

    let around = words.tokens.partition_point(|t| t.range.end <= span.start);

    words.tokens.get(around).is_some_and(|t| match t.kind {
        TokenKind::Ident => t.range == *span,
        TokenKind::Literal => {
            t.range.start < span.start
                && span.end < t.range.end
                && is_in_hole(&text[t.range.clone()], span.start - t.range.start)
        }
        _ => false,
    })
}

/// A name that the language itself gives, with one short sentence about it:
/// the functions that need no module, the variants of `Option` and `Result`,
/// and the types that are written the same in every program.
fn language_name<'a>(words: &Lexed, word_span: &Span, word: &str, at_span: Span) -> Option<Resolved<'a>> {
    // A name being declared is the program's, not the language's, even when
    // the declaration is too broken for the tree to hold it: `struct print`,
    // `val Ok`, `type usize`. (`let Ok value = …` is a pattern, not a
    // declaration of `Ok`, so `let` is not in this list.)
    let before = words.tokens[..words.tokens.partition_point(|t| t.range.end <= word_span.start)].last();

    if let Some(before) = before {
        if matches!(
            before.kind,
            TokenKind::Keyword(
                Keyword::Val
                    | Keyword::Struct
                    | Keyword::Enum
                    | Keyword::Trait
                    | Keyword::Const
                    | Keyword::Type
                    | Keyword::Impl
            )
        ) {
            return None;
        }
    }

    let language =
        |code: String, doc: &str| Some(Resolved::Language { code, doc: doc.to_string(), at_span: at_span.clone() });

    if let Some((_, sig)) = PRELUDE.iter().find(|(name, _)| *name == word) {
        let doc = match word {
            "print" => "Writes a value and a new line to the output.",
            "eprint" => "Writes a value and a new line to the error output.",
            "drop" => "Gives up a value here, so that it is dropped at this place.",
            "replace" => "Puts a new value in the place of an old one, and gives the old one back.",
            "assert" => "Stops the program if what it is given is not true.",
            "within" => "Runs a task, and stops it if it takes longer than the time that is given.",
            "join" => "Runs two tasks at the same time, and gives both results.",
            "join_all" => "Runs every task in a Vector at the same time, and gives every result.",
            "try_join" => "Runs two tasks at the same time, and stops at the first error.",
            "race" => "Runs two tasks at the same time, and gives the first result.",
            _ => "A function of the language, which needs no module.",
        };
        return language(format!("val {word} : {sig}"), doc);
    }

    let (code, doc) = match word {
        "Some" => ("Option.Some T", "An Option that has a value in it."),
        "None" => ("Option.None", "An Option that has no value in it."),
        "Ok" => ("Result.Ok T", "A Result that worked, with the value that it made."),
        "Err" => ("Result.Err E", "A Result that did not work, with the error that says why."),
        "Option" => ("enum Option<T>", "A value that may be there, as `Some`, or not there, as `None`."),
        "Result" => ("enum Result<T, E>", "What worked, as `Ok`, or what went wrong, as `Err`."),
        "bool" => ("bool", "A value that is `true` or `false`."),
        "char" => ("char", "One character of text."),
        "usize" => ("usize", "A whole number without a sign, as large as a place in memory."),
        "isize" => ("isize", "A whole number with a sign, as large as a place in memory."),
        "f32" => ("f32", "A number with a point, held in 32 bits."),
        "f64" => ("f64", "A number with a point, held in 64 bits."),
        _ => {
            if let Some((line, doc)) = built_in_type(word) {
                return language(line.to_string(), &doc);
            }

            // `u32` and `i64`: the letter says the sign, the number the bits.
            let Some((sign, bits)) = word.split_at_checked(1) else { return None };
            if !matches!(bits, "8" | "16" | "32" | "64" | "128") {
                return None;
            }

            let doc = match sign {
                "u" => format!("A whole number without a sign, held in {bits} bits."),
                "i" => format!("A whole number with a sign, held in {bits} bits."),
                _ => return None,
            };
            return language(word.to_string(), &doc);
        }
    };

    language(code.to_string(), doc)
}

/// The crate of a name that was brought in from Rust, when nothing more is
/// known of it than its name.
fn crate_name<'a>(full: &str, at_span: Span) -> Resolved<'a> {
    let doc = format!("`{}` comes from a Rust crate.", short_name(full));
    Resolved::Language { code: full.to_string(), doc, at_span }
}

/// The `Rust`, the crate and the modules of a `Rust.std.process.id`, but not
/// its last name: that one is a thing of the crate, with a type of its own.
fn rust_name<'a>(file_text: &str, word_span: &Span, file_range: &Span) -> Option<Resolved<'a>> {
    let is_part = |c: char| is_ident_char(c) || c == '.';
    let start = file_text[..word_span.start].trim_end_matches(is_part).len();
    let end = file_text.len() - file_text[word_span.end..].trim_start_matches(is_part).len();
    let path = &file_text[start..end];
    let mut parts = Vec::new();
    let mut at = start;

    for part in path.split('.') {
        parts.push((part, at..at + part.len()));
        at += part.len() + 1;
    }

    if parts.len() < 2 || parts[0].0 != "Rust" {
        return None;
    }

    let here = parts.iter().position(|(_, span)| span.start == word_span.start)?;
    let at_span = file_range.start + word_span.start..file_range.start + word_span.end;
    let language = |code: String, doc: String| Some(Resolved::Language { code, doc, at_span });

    match here {
        0 => language("Rust".into(), "The names of Rust crates, and of what is in them, start with `Rust.`.".into()),
        1 => language(format!("Rust.{}", parts[1].0), format!("The Rust crate `{}`.", parts[1].0)),
        _ if here + 1 < parts.len() => {
            let upto: Vec<&str> = parts[..=here].iter().map(|(part, _)| *part).collect();
            language(upto.join("."), format!("A module of the Rust crate `{}`.", parts[1].0))
        }
        _ => None,
    }
}

fn lookup_local<'a, 'b>(locals: &'b [Vec<LocalEntry<'a>>], name: &str) -> Option<&'b LocalEntry<'a>> {
    locals.iter().rev().flat_map(|s| s.iter().rev()).find(|e| e.name == name)
}

/// What a value that is a function says that it borrows. A name says what its own value does.
fn borrows_of_value<'a>(value: &Expr, locals: &[Vec<LocalEntry<'a>>]) -> Option<Cow<'a, Type>> {
    match &value.kind {
        ExprKind::Name(name) => {
            let written = lookup_local(locals, name)?.written_ty.clone();
            written.filter(|t| matches!(**t, Type::Fn { .. }))
        }
        _ => borrows_of_closure(value).map(Cow::Owned),
    }
}

/// `..rest` is a part of a Vector, so it is always a borrow.
fn as_borrow(written: Option<Cow<'_, Type>>) -> Option<Cow<'static, Type>> {
    let ty = match written.map(Cow::into_owned) {
        Some(ty @ Type::Ref { mutable: false, .. }) => ty,
        ty => Type::Ref { mutable: false, inner: Box::new(ty.unwrap_or(Type::Infer)) },
    };

    Some(Cow::Owned(ty))
}

/// The variable of `mut name`, `[first, ..rest]` or `… as name`.
fn last_word(sources: &Sources, span: &Span, name: &str) -> Span {
    let text = sources.text(span);
    let is_it = |t: &&nozomi_syntax::lexer::Token| t.kind == TokenKind::Ident && &text[t.range.clone()] == name;

    match lex(text).tokens.iter().rfind(is_it) {
        Some(t) => span.start + t.range.start..span.start + t.range.end,
        None => span.clone(),
    }
}

fn bind_pat<'a>(analysis: &Analysis, p: &'a Pat, written: Option<Cow<'a, Type>>, scope: &mut Vec<LocalEntry<'a>>) {
    let entry = |name: &'a str, mutable: bool, span: &Span, written_ty: Option<Cow<'a, Type>>| LocalEntry {
        name,
        mutable,
        span: last_word(&analysis.sources, span, name),
        ty: analysis.pats.get(&p.span).cloned(),
        written_ty,
        fn_def: None,
    };

    match &p.kind {
        PatKind::Bind { name, mutable } => scope.push(entry(name, *mutable, &p.span, written)),
        PatKind::Tuple(parts) => parts.iter().for_each(|sub| bind_pat(analysis, sub, None, scope)),
        PatKind::Variant { args, record, .. } => {
            let fields = record.iter().flat_map(|(fields, _)| fields).map(|(_, sub)| sub);
            args.iter().chain(fields).for_each(|sub| bind_pat(analysis, sub, None, scope));
        }
        PatKind::Struct { fields, .. } => fields.iter().for_each(|(_, sub)| bind_pat(analysis, sub, None, scope)),
        PatKind::Slice { before, rest, after } => {
            before.iter().chain(after).for_each(|sub| bind_pat(analysis, sub, None, scope));

            if let Some(Rest { name: Some(name), span }) = rest {
                scope.push(entry(name, false, span, as_borrow(written)));
            }
        }
        PatKind::As(inner, name) => {
            scope.push(entry(name, false, &p.span, written.clone()));
            bind_pat(analysis, inner, written, scope);
        }
        PatKind::Or(alts) => {
            if let Some(first) = alts.first() {
                bind_pat(analysis, first, written, scope);
            }
        }
        PatKind::Wild | PatKind::Unit | PatKind::Lit(_) | PatKind::Range { .. } => {}
    }
}

fn resolve_pat_at<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    p: &'a Pat,
    written: Option<Cow<'a, Type>>,
    global: usize,
) -> Option<Resolved<'a>> {
    if !contains(&p.span, global) {
        return None;
    }

    let ty = analysis.pats.get(&p.span).cloned();

    let of = match &ty {
        Some(Ty::Con(name, _)) => Some(name.clone()),
        _ => None,
    };

    let local = |name: &str, mutable: bool, span: Span, borrow: Option<Cow<'a, Type>>| Resolved::Local {
        name: name.to_string(),
        mutable,
        def_span: span.clone(),
        ty: ty.clone(),
        borrow,
        at_span: span,
    };

    match &p.kind {
        PatKind::Bind { name, .. } if is_cursor(name) => cursor(Place::Pattern(ty), &[]),
        PatKind::Variant { name, .. } if is_cursor(name) => cursor(Place::Variant(of), &[]),
        // `Shapes.Circle r`, with the cursor in `Shapes`.
        PatKind::Variant { path, .. } if path.first().is_some_and(|first| is_cursor(first)) => {
            cursor(Place::Pattern(ty), &[])
        }
        PatKind::Bind { name, mutable } => {
            // `~(order: Order)` has the type in it.
            let span = last_word(&analysis.sources, &p.span, name);
            contains(&span, global).then(|| local(name, *mutable, span, written))
        }
        PatKind::Tuple(parts) => parts.iter().find_map(|sub| resolve_pat_at(analysis, idx, sub, None, global)),
        PatKind::Variant { name, args, record, .. } => {
            let in_args = args.iter().find_map(|sub| resolve_pat_at(analysis, idx, sub, None, global));
            let in_record = || {
                let fields = record.as_ref().map_or(&[][..], |r| &r.0);
                resolve_in_fields(analysis, idx, with_fields(analysis, idx, &p.span, name), fields, global)
            };

            if let Some(found) = in_args.or_else(in_record) {
                return Some(found);
            }

            let (word, at_span) = word_at(analysis.sources.whole(), global)?;

            if word != short_name(name) {
                return None;
            }

            let Some(of) = analysis.variants.get(&p.span) else {
                return idx.find_struct(name).map(|def| Resolved::Struct { def, at_span });
            };

            let enum_def = *idx.enums.get(of.as_str())?;
            let variant = enum_def.variants.iter().find(|v| v.name == word)?;
            Some(Resolved::Variant { enum_def, variant, at_span })
        }
        PatKind::Struct { name, .. } if is_cursor(name) => cursor(Place::Pattern(ty), &[]),
        PatKind::Struct { name, fields, .. } => {
            let def = if name.is_empty() { idx.find_struct(&of?) } else { idx.find_struct(name) };
            resolve_in_fields(analysis, idx, def.map(Fields::Struct), fields, global)
        }
        PatKind::Slice { before, rest, after } => {
            if let Some(Rest { name: Some(name), span }) = rest {
                let span = last_word(&analysis.sources, span, name);

                if contains(&span, global) {
                    return Some(local(name, false, span, as_borrow(written)));
                }
            }

            before.iter().chain(after).find_map(|sub| resolve_pat_at(analysis, idx, sub, None, global))
        }
        PatKind::Or(alts) => {
            let mut found = alts.iter().find_map(|sub| resolve_pat_at(analysis, idx, sub, written.clone(), global))?;

            // `| .Left x | .Right x`: both are the same variable.
            let variable = if let Resolved::Both { local, .. } = &mut found { local } else { &mut found };

            if let Resolved::Local { name, def_span, .. } = variable {
                let mut first = Vec::new();
                bind_pat(analysis, p, None, &mut first);

                if let Some(entry) = first.iter().find(|e| e.name == name) {
                    *def_span = entry.span.clone();
                }
            }

            Some(found)
        }
        PatKind::As(inner, name) => {
            let span = last_word(&analysis.sources, &p.span, name);

            if contains(&span, global) {
                return Some(local(name, false, span, written));
            }

            resolve_pat_at(analysis, idx, inner, written, global)
        }
        _ => None,
    }
}

/// The names in `{ to, status: s }`, a pattern.
fn resolve_in_fields<'a>(
    analysis: &'a Analysis,
    idx: &SymbolIndex<'a>,
    def: Option<Fields<'a>>,
    fields: &'a [(String, Pat)],
    global: usize,
) -> Option<Resolved<'a>> {
    for (name, sub) in fields {
        if is_cursor(name) && contains(&sub.span, global) {
            return field_at_cursor(def, fields.iter().map(|f| &f.0), &[]);
        }

        if contains(&sub.span, global) {
            let local = resolve_pat_at(analysis, idx, sub, None, global);
            let is_short = is_shorthand(&analysis.sources, name, &sub.span);
            return if is_short { both(field_of(def, name, &sub.span), local) } else { local };
        }

        // `total: t`: the name before the colon.
        let before = before_value(&analysis.sources, &sub.span);

        if let Some(before) = before.strip_suffix(':').map(str::trim_end) {
            let name_span = before.len().saturating_sub(name.len())..before.len();

            if contains(&name_span, global) {
                return match is_cursor(name) {
                    true => field_at_cursor(def, fields.iter().map(|f| &f.0), &[]),
                    false => field_of(def, name, &name_span),
                };
            }
        }
    }

    None
}

pub fn expr_type<'a>(analysis: &'a Analysis, e: &Expr) -> Option<&'a Ty> {
    analysis.expr_types.get(&(e.span.start, e.span.end, expr_kind_tag(&e.kind)))
}

fn contains(span: &Span, offset: usize) -> bool {
    span.start <= offset && offset < span.end
}

fn span_in_file(span: &Span, file_range: &Span) -> bool {
    span.start >= file_range.start && span.start < file_range.end
}

/// If `byte_offset` sits right at the end of an identifier (e.g. `foo|`), step
/// back by one byte so hover and go-to-definition still hit `foo`.
fn adjust_offset(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    let at_ident = text[offset..].chars().next().is_some_and(is_ident_char);

    if !at_ident && offset > 0 {
        let prev = text[..offset].chars().next_back();

        if prev.is_some_and(is_ident_char) {
            return offset - prev.unwrap().len_utf8();
        }
    }

    offset
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn word_at(text: &str, offset: usize) -> Option<(&str, Span)> {
    let offset = offset.min(text.len());
    let mut start = offset;

    while start > 0 {
        let ch = text[..start].chars().next_back()?;

        if !is_ident_char(ch) {
            break;
        }

        start -= ch.len_utf8();
    }

    let mut end = offset;

    while end < text.len() {
        let ch = text[end..].chars().next()?;

        if !is_ident_char(ch) {
            break;
        }

        end += ch.len_utf8();
    }

    (start < end).then(|| (&text[start..end], start..end))
}

/// The first line of a declaration, after its attributes: `struct Args deriving Parser`.
pub fn head_line(sources: &Sources, item_span: &Span) -> Span {
    let text = sources.text(item_span);
    let line_from = |start: usize| {
        let line = sources.whole()[start..item_span.end].lines().next().unwrap_or("");
        start..start + line.len()
    };

    // Most have no attribute, and the code of a long function has many words.
    if text.starts_with(char::is_alphabetic) {
        return line_from(item_span.start);
    }

    let tokens = lex(text).tokens;
    let mut words = tokens.iter().map(|t| &text[t.range.clone()]).enumerate().peekable();

    while words.next_if(|(_, word)| *word == "#").is_some() {
        let mut open = 0;

        for (_, word) in words.by_ref() {
            open += i32::from(word == "[") - i32::from(word == "]");

            if open == 0 {
                break;
            }
        }
    }

    line_from(item_span.start + words.peek().map_or(0, |(i, _)| tokens[*i].range.start))
}

/// The `level` of `Heat.level kettle`, `kettle |> Heat.level` and `kettles.map Heat.level`. They are
/// a `kettle.level#Heat` in the tree, where the `Heat` isn't a part of its own.
fn member_by_trait(sources: &Sources, e: &Expr, base: &Expr, member: &str) -> Option<Span> {
    let (name, _) = member.split_once('#').filter(|(_, tr)| tr.starts_with(char::is_uppercase))?;
    let is_fun = matches!(&base.kind, ExprKind::Name(n) if is_made_up(n));

    let around = match is_fun {
        true => vec![e.span.clone()],
        false => vec![e.span.start..base.span.start, base.span.end..e.span.end],
    };

    around.into_iter().filter(|part| part.start < part.end).find_map(|part| {
        let text = sources.text(&part);

        // It comes after a dot and the name of the trait.
        let is_trait = |t: &Span| {
            let after = text[t.end..].strip_prefix('.');
            text[t.clone()].starts_with(char::is_uppercase) && after.is_some_and(|after| after.starts_with(name))
        };
        let of = lex(text).tokens.into_iter().map(|t| t.range).find(is_trait)?;
        let start = part.start + of.end + 1;
        Some(start..start + name.len())
    })
}

/// Is this where the program starts? A method can have that name too.
pub fn is_main(analysis: &Analysis, def: &FnDef) -> bool {
    let is_it = |item: &Stmt| matches!(item, Stmt::Fns { fns, .. } if fns.iter().any(|f| std::ptr::eq(f, def)));
    def.name == "main" && analysis.file.items.iter().any(is_it)
}

/// Narrow a declaration's full span (`let foo ... = ...` or `struct Foo ...`)
/// to its identifier token span.
pub fn find_name_span(sources: &Sources, item_span: &Span, full_name: &str) -> Span {
    let name = without_traits(full_name);
    let want = short_name(&name);
    let head = head_line(sources, item_span);
    let head_text = sources.text(&head);

    for t in lex(head_text).tokens {
        if t.kind == TokenKind::Ident && &head_text[t.range.clone()] == want {
            return (head.start + t.range.start)..(head.start + t.range.end);
        }
    }

    item_span.start..item_span.start.saturating_add(want.len()).min(item_span.end)
}

fn find_self_span(sources: &Sources, fn_span: &Span) -> Span {
    let text = sources.text(fn_span);
    let head = text.lines().next().unwrap_or(text);

    for t in lex(head).tokens {
        if t.kind == TokenKind::Ident && &head[t.range.clone()] == "self" {
            return (fn_span.start + t.range.start)..(fn_span.start + t.range.end);
        }
    }

    fn_span.start..fn_span.start
}

pub fn find_field_span(sources: &Sources, struct_span: &Span, field_name: &str) -> Option<Span> {
    let text = sources.text(struct_span);
    let first_len = text.split_inclusive('\n').next().map_or(0, str::len);
    let mut off = first_len;

    for line in text[first_len..].split_inclusive('\n') {
        let trimmed = line.trim_start();

        if let Some(rest) = trimmed.strip_prefix(field_name) {
            if rest.trim_start().starts_with(':') {
                let col = line.len() - trimmed.len();
                let start = struct_span.start + off + col;
                return Some(start..start + field_name.len());
            }
        }

        off += line.len();
    }

    None
}

pub fn find_variant_span(sources: &Sources, enum_span: &Span, variant_name: &str) -> Option<Span> {
    let text = sources.text(enum_span);
    let first_len = text.split_inclusive('\n').next().map_or(0, str::len);
    let mut off = first_len;

    for line in text[first_len..].split_inclusive('\n') {
        if let Some(pipe) = line.find('|') {
            let after_pipe = &line[pipe + 1..];
            let trimmed = after_pipe.trim_start();

            if let Some(rest) = trimmed.strip_prefix(variant_name) {
                if rest.is_empty() || !rest.chars().next().unwrap().is_alphanumeric() && !rest.starts_with('_') {
                    let col = pipe + 1 + (after_pipe.len() - trimmed.len());
                    let start = enum_span.start + off + col;
                    return Some(start..start + variant_name.len());
                }
            }
        }

        off += line.len();
    }

    None
}

/// Extract `///` doc comments directly above `span` (falling back to `.nzi` if
/// present in `analysis.interface_spans`).
pub fn doc_comment(analysis: &Analysis, span: &Span) -> Option<String> {
    doc_above(&analysis.sources, span)
        .or_else(|| analysis.interface_spans.get(span).and_then(|nzi| doc_above(&analysis.sources, nzi)))
}

pub fn doc_above(sources: &Sources, span: &Span) -> Option<String> {
    let (_, text, at) = sources.locate(span);
    doc_above_line(text, at.start.min(text.len()))
}

// ------------------------------------------------------------- type formatting

/// The types in `t` that nothing says, in the order they are written.
fn open_types(t: &Ty) -> Vec<u32> {
    match t {
        Ty::Var(v) => vec![*v],
        Ty::Con(_, items) | Ty::Tuple(items) => items.iter().flat_map(open_types).collect(),
        Ty::Fn(params, result) => params.iter().map(|p| &p.ty).chain([&**result]).flat_map(open_types).collect(),
        Ty::Param(_) | Ty::Error => Vec::new(),
    }
}

pub struct TypeFormatter<'a> {
    analysis: &'a Analysis,
    at: Span,
    var_names: HashMap<u32, String>,
    used: Vec<String>,
}

impl<'a> TypeFormatter<'a> {
    pub fn new(analysis: &'a Analysis, at: Span, existing_generics: &[String]) -> Self {
        TypeFormatter { analysis, at, var_names: HashMap::new(), used: existing_generics.to_vec() }
    }

    pub fn new_generics(&self) -> Vec<String> {
        let mut pairs: Vec<(u32, &String)> = self.var_names.iter().map(|(k, v)| (*k, v)).collect();
        pairs.sort_by_key(|(k, _)| *k);
        pairs.into_iter().map(|(_, v)| v.clone()).collect()
    }

    /// The letters of type parameters, in the order they were given.
    pub fn letters(&self) -> &[String] {
        &self.used
    }

    /// Gives all types in `t` that can be any type this name.
    pub fn name_all(&mut self, t: &Ty, name: &str) {
        for v in open_types(t) {
            self.var_names.insert(v, name.into());
        }
    }

    /// Gives all types in `t` that can be any type a letter, also those that can only be a number.
    /// For the header of a function, which says the same whatever a call gives it.
    pub fn give_letters(&mut self, t: &Ty) {
        for v in open_types(t) {
            self.letter(v);
        }
    }

    /// Is this only known to be a number?
    pub fn is_open_number(&self, t: &Ty) -> bool {
        matches!(t, Ty::Var(v) if self.analysis.numbers.contains_key(v) && !self.var_names.contains_key(v))
    }

    /// Is every part of this type one that the program can name?
    pub fn is_known(&self, t: &Ty) -> bool {
        match t {
            Ty::Var(v) => self.var_names.contains_key(v) || self.analysis.numbers.contains_key(v),
            Ty::Con(_, items) | Ty::Tuple(items) => items.iter().all(|t| self.is_known(t)),
            Ty::Fn(params, result) => params.iter().map(|p| &p.ty).chain([&**result]).all(|t| self.is_known(t)),
            Ty::Param(p) => (*p as usize) < self.analysis.params.len(),
            Ty::Error => false,
        }
    }

    fn name_var(&mut self, v: u32) -> String {
        match self.analysis.numbers.get(&v) {
            Some(number) if !self.var_names.contains_key(&v) => number.to_string(),
            _ => self.letter(v),
        }
    }

    fn letter(&mut self, v: u32) -> String {
        if let Some(existing) = self.var_names.get(&v) {
            return existing.clone();
        }

        let letter = ('A'..='Z')
            .map(String::from)
            .chain((1..).map(|n| format!("T{n}")))
            .find(|n| !self.used.contains(n) && !self.analysis.params.iter().any(|p| p.0 == *n))
            .unwrap();
        self.used.push(letter.clone());
        self.var_names.insert(v, letter.clone());
        letter
    }

    pub fn format_ty(&mut self, t: &Ty) -> String {
        self.format_ty_with_borrow(t, None)
    }

    /// The type, with the borrows that `written` has. The one that was found has none.
    pub fn format_ty_with_borrow(&mut self, t: &Ty, written: Option<&Type>) -> String {
        let shown = self.shown(t, written);

        // As in the errors: "a whole number", and `Vector<whole number>`.
        match self.is_open_number(t) && !matches!(written, Some(Type::Ref { .. })) {
            true => format!("a {shown}"),
            false => shown,
        }
    }

    fn shown(&mut self, t: &Ty, written: Option<&Type>) -> String {
        if let Some(Type::Ref { mutable, inner }) = written {
            let borrow = if *mutable { "&mut " } else { "&" };
            return format!("{borrow}{}", self.part(t, Some(inner), Around::Borrow));
        }

        let is_one = |args: &[Ty]| args.len() == 1;

        match t {
            Ty::Var(v) => self.name_var(*v),
            Ty::Con(n, args) if n == "Option" && is_one(args) => {
                format!("{}?", self.part(&args[0], part_of(written, 0, 1), Around::Option))
            }
            Ty::Con(n, args) if n == ASYNC && is_one(args) => {
                format!("async {}", self.part(&args[0], part_of(written, 0, 1), Around::Arrow))
            }
            Ty::Con(n, args) if n == "MutPtr" && is_one(args) => {
                format!("*mut {}", self.part(&args[0], None, Around::Borrow))
            }
            Ty::Con(n, args) if n == "ConstPtr" && is_one(args) => {
                format!("*const {}", self.part(&args[0], None, Around::Borrow))
            }
            Ty::Con(n, args) => {
                let short = self.short_type_name(n);

                if args.is_empty() {
                    short
                } else {
                    format!("{short}<{}>", self.parts(args, written).join(", "))
                }
            }
            Ty::Tuple(items) => format!("({})", self.parts(items, written).join(", ")),
            Ty::Fn(params, result) => {
                let count = params.len() + 1;
                let mut parts = Vec::new();

                for (i, p) in params.iter().enumerate() {
                    let ty = self.part(&p.ty, part_of(written, i, count), Around::Arrow);

                    parts.push(match &p.label {
                        Some(l) => format!("~{l}:{ty}"),
                        None => ty,
                    });
                }

                if parts.is_empty() {
                    parts.push("()".into());
                }

                parts.push(self.part(result, part_of(written, params.len(), count), Around::Arrow));
                parts.join(" -> ")
            }
            Ty::Param(p) => {
                self.analysis.params.get(*p as usize).map(|(name, _)| name.clone()).unwrap_or_else(|| "_".into())
            }
            Ty::Error => "_".into(),
        }
    }

    fn parts(&mut self, items: &[Ty], written: Option<&Type>) -> Vec<String> {
        let count = items.len();
        items.iter().enumerate().map(|(i, t)| self.shown(t, part_of(written, i, count))).collect()
    }

    /// A type inside another one, in parentheses if it needs them there.
    fn part(&mut self, t: &Ty, written: Option<&Type>, around: Around) -> String {
        let shown = self.shown(t, written);

        let is_open = match t {
            _ if matches!(written, Some(Type::Ref { .. })) => false,
            Ty::Fn(..) => true,
            Ty::Con(n, _) if n == ASYNC => around != Around::Arrow,
            Ty::Con(n, _) if n == "Option" => around == Around::Borrow,
            _ => false,
        };

        if is_open {
            format!("({shown})")
        } else {
            shown
        }
    }

    /// A written type, with names as this place of the program writes them.
    pub fn format_written(&self, t: &Type) -> String {
        let mut t = t.clone();
        self.shorten(&mut t);
        nozomi_compiler::print::ty(&t)
    }

    fn shorten(&self, t: &mut Type) {
        match t {
            Type::Path { segments, args } => {
                *segments = vec![self.short_type_name(&segments.join("."))];
                args.iter_mut().for_each(|t| self.shorten(t));
            }
            Type::Ref { inner: t, .. } | Type::Ptr { inner: t, .. } => self.shorten(t),
            Type::Array { elem: t, .. } | Type::Slice(t) | Type::Option(t) => self.shorten(t),
            Type::Tuple(items) => items.iter_mut().for_each(|t| self.shorten(t)),
            Type::Fn { params, ret } => {
                params.iter_mut().for_each(|t| self.shorten(t));
                self.shorten(ret);
            }
            Type::Dyn(name) => *name = self.short_type_name(name),
            Type::Infer => {}
        }
    }

    fn short_type_name(&self, full: &str) -> String {
        if let Some(s) = self.analysis.names.of(&self.at, full) {
            return s;
        }

        match full {
            CORE_VECTOR => "Vector".into(),
            CORE_STRING => "String".into(),
            CORE_MAP => "Map".into(),
            _ => written_name(full).to_string(),
        }
    }
}

/// What a type is a part of: `&T`, `T?`, or `T -> T`.
#[derive(Clone, Copy, PartialEq)]
enum Around {
    Borrow,
    Option,
    Arrow,
}

/// How part `i` of a type is written, if that has `count` parts too.
fn part_of(written: Option<&Type>, i: usize, count: usize) -> Option<&Type> {
    match written? {
        Type::Path { args: parts, .. } | Type::Tuple(parts) if parts.len() == count => parts.get(i),
        Type::Option(inner) if count == 1 => Some(inner),
        // `()` is the one parameter of a function without any.
        Type::Fn { params, ret } if params.is_empty() && count == 2 => (i == 1).then_some(&**ret),
        Type::Fn { params, ret } if params.len() + 1 == count => params.get(i).or(Some(ret)),
        _ => None,
    }
}

/// The borrows in the type of a name for `value`, which is written at `at`.
pub fn borrows_of<'a>(analysis: &'a Analysis, value: &Expr, at: usize) -> Option<Cow<'a, Type>> {
    let found = analysis.borrows.get(&at);

    match borrows_of_closure(value) {
        Some(written) => Some(Cow::Owned(type_of_fun(&written, found))),
        None => found.map(Cow::Borrowed),
    }
}

/// Format a function or method as a Nozomi `val` signature using inferred types
/// and borrow modes.
pub fn format_fn_val(analysis: &Analysis, f: &FnDef, owner: Option<&str>) -> String {
    let (head, parts) = fn_val_parts(analysis, f, owner);
    head + &parts.join(" -> ")
}

/// The type the check found for a function. A Rust function has none of its own: all of
/// them are at the `use` that brings them in, and their types are written.
pub fn fn_type<'a>(analysis: &'a Analysis, f: &FnDef) -> Option<&'a Ty> {
    if is_foreign(f) {
        return None;
    }

    analysis.fn_types.get(&f.span)
}

/// `val greet : `, and what the arrows are between: `self`, the parameters and the result.
pub fn fn_val_parts(analysis: &Analysis, f: &FnDef, owner: Option<&str>) -> (String, Vec<String>) {
    let mut fmt = TypeFormatter::new(analysis, f.span.clone(), &f.generics);
    let mut parts = Vec::new();

    if let Some(recv) = f.receiver {
        let base = match recv {
            Receiver::Ref => "&self",
            Receiver::RefMut => "&mut self",
            Receiver::Value => "self",
        };

        let owner_short = owner.map(short_name).unwrap_or("");
        let fields = f
            .listed_self
            .as_ref()
            .and_then(|ls| ls.fields.as_ref())
            .or_else(|| analysis.own_fields.get(&[owner_short.to_string(), f.name.clone()]));
        match fields {
            Some(fs) if !fs.is_empty() => parts.push(format!("{base} {{ {} }}", fs.join(", "))),
            _ => parts.push(base.to_string()),
        }
    }

    let fn_ty = fn_type(analysis, f);

    let (param_tys, ret_ty) = match fn_ty {
        Some(Ty::Fn(ps, r)) => {
            let ps = if f.receiver.is_some() && !ps.is_empty() { &ps[1..] } else { ps.as_slice() };
            (Some(ps), Some(r.as_ref()))
        }
        _ => (None, None),
    };

    param_tys.into_iter().flatten().map(|p| &p.ty).chain(ret_ty).for_each(|t| fmt.give_letters(t));
    let of_rust = trait_method(&f.name);

    for (i, p) in f.params.iter().enumerate() {
        if i == 0 && of_rust.is_some() {
            let base = match p.ty {
                Some(Type::Ref { mutable: true, .. }) => "&mut self",
                Some(Type::Ref { .. }) => "&self",
                _ => "self",
            };
            parts.push(base.into());
            continue;
        }

        let borrow = p.ty.as_ref().or_else(|| analysis.borrows.get(&p.pat.span.start));

        let ty_str = match param_tys.and_then(|ps| ps.get(i)) {
            Some(fp) => fmt.part(&fp.ty, borrow, Around::Arrow),
            None => p.ty.as_ref().map(|t| fmt.format_written(t)).unwrap_or_else(|| "_".into()),
        };

        match &p.label {
            Some(label) => {
                let def = p.default.as_ref().map(|e| format!(" = {}", analysis.sources.text(&e.span).trim()));
                parts.push(format!("~{label}:{ty_str}{}", def.unwrap_or_default()));
            }
            None => parts.push(ty_str),
        }
    }

    if parts.is_empty() {
        parts.push("()".into());
    }

    let of_closure = borrows_of_closure(&f.body);
    let ret_borrow = f.ret.as_ref().or_else(|| analysis.borrows.get(&f.span.start)).or(of_closure.as_ref());

    let mut ret_str = match ret_ty {
        Some(r) => fmt.part(r, ret_borrow, Around::Arrow),
        None => f.ret.as_ref().map(|t| fmt.format_written(t)).unwrap_or_else(|| "_".into()),
    };

    if f.is_async && !ret_str.starts_with("async ") {
        ret_str = format!("async {ret_str}");
    }

    parts.push(ret_str);

    let mut generics: Vec<String> = f
        .generics
        .iter()
        .map(|g| {
            let bounds = f.bounds.iter().find(|b| b.param == *g).map(|b| &b.traits[..]).unwrap_or_default();
            // `integer usize` is a name that only the compiler knows.
            let bounds = bounds.iter().map(|t| if t.starts_with(ASKED) { short_name(t) } else { t });
            let bounds = bounds.filter(|t| !t.contains(' '));
            let bounds = bounds.collect::<Vec<_>>().join(" + ");

            if bounds.is_empty() {
                g.clone()
            } else {
                format!("{g}: {bounds}")
            }
        })
        .collect();
    generics.extend(fmt.new_generics());
    let gen_str = if generics.is_empty() { String::new() } else { format!("<{}>", generics.join(", ")) };
    let unsafe_prefix = if f.is_unsafe { "unsafe " } else { "" };
    let name = of_rust.unwrap_or_else(|| short_name(&f.name));
    let name = name.split('#').next().unwrap_or(name);
    (format!("{unsafe_prefix}val {name}{gen_str} : "), parts)
}
