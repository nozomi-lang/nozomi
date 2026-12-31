//! `nozomi build --c`: a Nozomi file as a library for C, with a header. What the `.nzi`
//! next to it lists is what the header has.

use super::*;
use crate::ast::Receiver;
use crate::build::{c_library, with_c_libraries};
use crate::check::int_range;
use crate::core::{Expr, Field, Kind, ListedFn, TypeKind};
use crate::eval::type_last_name;
use crate::rust::{print_for_c, ForC, Hidden};
use std::collections::HashSet;

/// The files of a library, and what `nozomi check` would say about the source.
pub struct MadeForC {
    /// `pricing`
    name: String,
    header: String,
    /// Where each was made, and its name: `libpricing.a`, and `libpricing.dylib` or `libpricing.so`.
    libraries: Vec<(PathBuf, String)>,
    pub warnings: Vec<CheckError>,
    pub sources: Sources,
}

const MADE: &str = "// Made by `nozomi build --c";

/// The library for the file `path`: `name` starts every name in C. `work` is a folder for what
/// `rustc` makes.
pub fn to_c(path: &str, name: &str, source: &str, work: &Path) -> Result<MadeForC, BuildError> {
    let name = checked_name(name).map_err(BuildError::Tool)?;
    let nzi = Path::new(path).with_extension("nzi");
    let text = std::fs::read_to_string(&nzi).map_err(|e| BuildError::Tool(no_interface(path, &nzi, &e, "C")))?;
    let found = RefCell::new((Vec::new(), Vec::new()));
    let lower = &|file: &'_ File, typed: Typed<'_>, crates: &'_ Crates| {
        let (listed, functions, structs) = listed_for_c(&name, &text, file)?;
        let mut program = lower_listed(file, typed, crates, &listed)?;
        let kept = kept_borrows(&program, &listed);

        if !kept.is_empty() {
            return Err(kept);
        }

        let is_shown = |s: &&Struct| !s.is_hidden;
        let is_shown = |t: &Ty| matches!(t, Ty::Named(n, _) if structs.iter().filter(is_shown).any(|s| s.full == *n));
        program.types.iter_mut().filter(|t| is_shown(&t.ty)).for_each(|t| t.is_c = true);
        found.replace((functions, structs));
        Ok(program)
    };
    let t = with_c_libraries(translate_with(path, source, lower, false, None, CratesFor::Elsewhere)?)?;
    let (functions, structs) = found.take();

    if functions.is_empty() {
        let help = "write a `val` line for each function that C can call".to_string();
        let e = CheckError::new("not-for-c", &(0..0), "nothing is listed for C here");
        let e = CheckError { help: Some(help), ..e };
        return Err(BuildError::Program(vec![e], Sources::of(&nzi.to_string_lossy(), &text)));
    }

    let shown = t.sources.renamed(|file| shown_path(Path::new(path), file));
    let hidden: Vec<Hidden> = structs.iter().filter(|s| s.is_hidden).map(|s| s.hidden(&name)).collect();
    let print = |copied: &'_ _| print_for_c(&t.program, &shown, copied, &functions, &hidden);
    let libraries = c_library(&t, print, work, &name)?;
    let file = Path::new(path).file_name().unwrap_or_default().to_string_lossy();
    let head = format!("{MADE} {file}`. Changes here are lost.\n");
    let header = Header { program: &t.program, name: &name, structs: &structs };
    let header = head + &header.text(&self::header(&text), &functions);
    Ok(MadeForC { name, header, libraries, warnings: t.warnings, sources: t.sources })
}

impl MadeForC {
    /// Write all of it to a folder, unless there is a header that somebody wrote.
    pub fn write(&self, out: &Path) -> Result<(), String> {
        let header = out.join(format!("{}.h", self.name));

        if std::fs::read_to_string(&header).is_ok_and(|text| !text.starts_with(MADE)) {
            return Err(format!(
                "`{}` isn't from `nozomi build --c`, and would be lost: choose another folder for `-o`",
                header.display()
            ));
        }

        let cannot = |path: &Path, e: std::io::Error| format!("cannot write `{}`: {e}", path.display());
        std::fs::create_dir_all(out).map_err(|e| cannot(out, e))?;

        for (library, name) in &self.libraries {
            let to = out.join(name);
            // A program that runs now keeps the old one.
            _ = std::fs::remove_file(&to);
            std::fs::copy(library, &to).map_err(|e| cannot(&to, e))?;
        }

        std::fs::write(&header, &self.header).map_err(|e| cannot(&header, e))
    }
}

fn checked_name(name: &str) -> Result<String, String> {
    let is_word = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');

    if is_word && name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Ok(name.to_string());
    }

    Err(format!(
        "every name in C starts with that of the file, and `{name}` can't be one: \
         use letters, digits and `_`, as in `my_prices.nz`"
    ))
}

// ------------------------------------------------------------- the interface

struct Struct {
    /// Its name in the program.
    full: String,
    /// What is above it and its fields, as in `Item`.
    docs: Vec<(String, String, Span)>,
    /// The `.nzi` doesn't show its fields.
    is_hidden: bool,
}

type ForHeader = (Listed, Vec<ForC>, Vec<Struct>);

fn listed_for_c(library: &str, text: &str, file: &File) -> Result<ForHeader, Vec<CheckError>> {
    // The first module is the file itself, with its text and then that of its interface.
    let interface = &file.interfaces[0];
    let start = interface.inside[1].start;
    let there = |span: &Span| span.start + start..span.end + start;
    let mut listed = Listed { file: interface.file.clone(), is_for_c: true, ..Listed::default() };
    let (mut found, mut structs, mut wrong) = (Vec::new(), Vec::new(), Vec::new());

    let refused = |name: &str, span: &Span, why: &str, help: &str| {
        let message = format!("`{name}` can't be in a library for C: {why}");
        let e = CheckError::new("not-for-c", &there(span), message);
        CheckError { help: Some(help.into()), ..e }
    };

    for item in nozomi_syntax::parser::parse_file(text).0.items {
        let mut refuse = |name: &str, span: &Span, why: &str, help: &str| wrong.push(refused(name, span, why, help));
        let is_const = |name: &str| file.items.iter().any(|i| matches!(i, Stmt::Const { name: n, .. } if n == name));

        match item {
            Stmt::Struct(s) if !s.generics.is_empty() => {
                refuse(&s.name, &s.span, "it is generic", "list a struct for each type that C needs");
            }
            Stmt::Struct(s) => {
                let full = interface.types.keys().find(|full| short_name(full) == s.name);
                let full = full.cloned().unwrap_or(s.name);
                let (docs, is_hidden) = (with_text(&s.attributes, text), s.fields.is_empty());

                if is_hidden {
                    listed.hidden.push(full.clone());
                }

                listed.types.push((full.clone(), vec![], there(&s.span)));
                structs.push(Struct { full, docs, is_hidden });
            }
            Stmt::Val(v) if v.in_package => {}
            Stmt::Val(v) if is_const(&v.name) => found.push((v, ListedAs::Const)),
            Stmt::Val(v) => found.push((v, ListedAs::Fn)),
            // The function that frees one runs it.
            Stmt::Impl(i) if i.trait_name.as_ref().and_then(type_last_name).as_deref() == Some("Drop") => {}
            Stmt::Impl(ImplDef { trait_name: Some(tr), span, .. }) => {
                let shown = format!("impl {}", crate::print::ty(&tr));
                refuse(&shown, &span, "C has no traits", "list a function that does the same");
            }
            Stmt::Impl(i) => {
                let of = type_last_name(&i.ty).unwrap_or_default();
                let methods = i.items.into_iter().filter_map(|m| if let Stmt::Val(v) = m { Some(v) } else { None });
                found.extend(methods.filter(|v| !v.in_package).map(|v| (v, ListedAs::Method(of.clone()))));
            }
            Stmt::Enum(e) => {
                let help = "leave it out, and give a number that stands for it, such as an `i32`";
                refuse(&e.name, &e.span, "C can't check that a value is one of its cases", help);
            }
            Stmt::Type(t) if t.is_distinct => {
                refuse(&t.name, &t.span, "C has no `distinct` types", "leave it out, and give what is in it");
            }
            Stmt::Trait(t) => refuse(&t.name, &t.span, "it is a trait", "list functions for each type that C needs"),
            Stmt::Mod { name, span } => {
                refuse(&name, &span, "it is a module", "list functions that call those of the module");
            }
            _ => {}
        }
    }

    // An error about a type is enough.
    if !wrong.is_empty() {
        return Err(wrong);
    }

    let name_of = |s: &Struct| format!("{library}_{}", short_name(&s.full));
    let freeing: Vec<String> = structs.iter().filter(|s| s.is_hidden).map(|s| free(&name_of(s))).collect();
    let mut taken: HashSet<String> = structs.iter().map(name_of).chain(freeing.iter().cloned()).collect();
    let mut functions = Vec::new();

    for (v, part) in found {
        let (part, shown) = match part {
            ListedAs::Method(of) => {
                let shown = format!("{of}.{}", v.name);

                let Some(of) = structs.iter().find(|s| short_name(&s.full) == of) else {
                    let help = format!("write `struct {of}` in it, with its fields or without");
                    let why = format!("`{}` doesn't show the type `{of}`", listed.file);
                    wrong.push(refused(&shown, &v.span, &why, &help));
                    continue;
                };

                (ListedAs::Method(of.full.clone()), shown)
            }
            part => (part, v.name.clone()),
        };

        let name = format!("{library}_{}", shown.replace('.', "_"));

        if freeing.contains(&name) {
            let help = "leave it out: what `impl Drop` has to do is done there";
            wrong.push(refused(&shown, &v.span, &format!("`{name}` is there already, to free one"), help));
        } else if !taken.insert(name.clone()) {
            let why = format!("there is another `{name}`");
            wrong.push(refused(&shown, &v.span, &why, "give one of them another name"));
        }

        let borrowed = v.receiver.iter().map(|r| *r == Receiver::Ref);
        let borrowed = borrowed.chain(v.params.iter().map(|p| matches!(p.ty, Type::Ref { .. }))).collect();
        functions.push(ForC { name, docs: docs_above(text, v.span.start), borrowed, number: listed.parts.len() });
        listed.parts.push((v.name, part, there(&v.span)));
    }

    if wrong.is_empty() {
        Ok((listed, functions, structs))
    } else {
        Err(wrong)
    }
}

/// `pricing_Basket_free`
fn free(name: &str) -> String {
    format!("{name}_free")
}

/// C can keep a value for as long as it wants, and nobody says how long what it borrows stays.
fn kept_borrows(program: &Program, listed: &Listed) -> Vec<CheckError> {
    let is_kept = |name: &&String| program.holds(&Ty::Named(name.to_string(), vec![]));
    let refused = listed.hidden.iter().filter(is_kept).map(|name| {
        let span = listed.types.iter().find(|t| t.0 == *name).map_or(0..0, |t| t.2.clone());
        let why = "it has a borrow or a function in it, and C can keep it for longer";
        let e =
            CheckError::new("not-for-c", &span, format!("`{}` can't be in a library for C: {why}", short_name(name)));
        CheckError { help: Some("keep the value itself in it, or a copy made with `.clone`".into()), ..e }
    });
    refused.collect()
}

// ------------------------------------------------------------- the header

struct Header<'a> {
    program: &'a Program,
    name: &'a str,
    structs: &'a [Struct],
}

impl Header<'_> {
    fn text(&self, about: &[String], functions: &[ForC]) -> String {
        let guard = format!("{}_H", self.name.to_uppercase());
        let mut out = String::new();

        if !about.is_empty() {
            out += &format!("\n{}\n", lines(about, ""));
        }

        out += &format!("\n#ifndef {guard}\n#define {guard}\n\n");
        out += "#include <stdbool.h>\n#include <stddef.h>\n#include <stdint.h>\n\n";
        out += "#ifdef __cplusplus\nextern \"C\" {\n#endif\n";

        if !self.structs.is_empty() {
            out.push('\n');
        }

        for s in self.structs {
            let name = self.struct_name(&s.full);
            let docs = if s.is_hidden { self.docs(s, "") } else { String::new() };
            let gap = if docs.is_empty() { "" } else { "\n" };
            out += &format!("{gap}{docs}typedef struct {name} {name};\n");
        }

        for s in self.in_order().into_iter().filter(|s| !s.is_hidden) {
            out += &format!("\n{}struct {} {{\n", self.docs(s, ""), self.struct_name(&s.full));

            for f in self.fields(s) {
                out += &self.docs(s, &f.name);
                out += &format!("    {};\n", self.declared(&f.ty, &word(&f.name)));
            }

            out += "};\n";
        }

        let mut is_after_define = false;

        for f in functions {
            let listed = &self.program.listed[f.number];
            let docs = f.docs.iter().map(|line| comment(line) + "\n").collect::<String>();

            if let Some(value) = listed.constant.as_ref().and_then(constant) {
                let gap = if is_after_define && docs.is_empty() { "" } else { "\n" };
                out += &format!("{gap}{docs}#define {} {value}\n", f.name);
                is_after_define = true;
                continue;
            }

            let (params, gone) = self.params(listed, &f.borrowed);
            let docs = docs
                + &gone.iter().map(|x| format!("/// `{x}` is gone then: don't use or free it.\n")).collect::<String>();

            let (ret, docs) = match self.hidden_in(&listed.ret) {
                Some((of, can_be_null)) => {
                    let null = if can_be_null { "Can give `NULL`. " } else { "" };
                    let free = free(&self.struct_name(&of.full));
                    (Ty::Ptr(Box::new(of.ty()), true), format!("{docs}/// {null}Free it with `{free}`.\n"))
                }
                None => (listed.ret.clone(), docs),
            };

            out += &format!("\n{docs}{};\n", self.declared(&ret, &format!("{}({params})", f.name)));
        }

        for s in self.structs.iter().filter(|s| s.is_hidden) {
            let name = self.struct_name(&s.full);
            out += &format!("\n/// `self` can be `NULL`.\nvoid {}({name} *self);\n", free(&name));
        }

        out + "\n#ifdef __cplusplus\n}\n#endif\n\n#endif\n"
    }

    /// The struct without fields that this gives, and whether there can be none.
    fn hidden_in(&self, t: &Ty) -> Option<(&Struct, bool)> {
        let (of, can_be_null) = if let Ty::Option(t) = t { (&**t, true) } else { (t, false) };
        self.structs.iter().find(|s| s.is_hidden && s.ty() == *of).map(|s| (s, can_be_null))
    }

    /// `const pricing_Item *items, size_t items_len`, and the names of those that C doesn't have
    /// any more after the call.
    fn params(&self, f: &ListedFn, borrowed: &[bool]) -> (String, Vec<String>) {
        let mut names: Vec<String> = f.params.iter().map(|p| word(&p.0)).collect();
        let (mut out, mut gone) = (Vec::new(), Vec::new());

        for (i, ((_, t), is_borrowed)) in f.params.iter().zip(borrowed).enumerate() {
            if names[i].is_empty() {
                names[i] = free_name(format!("value_{}", i + 1), &names);
            }

            let to = |t: &Ty, is_mut: bool| self.declared(&Ty::Ptr(Box::new(t.clone()), is_mut), &names[i]);

            let (param, has_length) = match (t, t.strip()) {
                (Ty::RefMut(_), of) => (to(of, true), false),
                (_, Ty::Str) => (format!("const char *{}", names[i]), true),
                (_, Ty::Vector(item)) => (to(item, false), true),
                (_, of) if *is_borrowed => (to(of, false), false),
                _ if self.hidden_in(t).is_some() => {
                    gone.push(names[i].clone());
                    (to(t, true), false)
                }
                _ => (self.declared(t, &names[i]), false),
            };

            out.push(param);

            if has_length {
                names.push(free_name(format!("{}_len", names[i]), &names));
                out.push(format!("size_t {}", names[names.len() - 1]));
            }
        }

        let params = if out.is_empty() { "void".into() } else { out.join(", ") };
        (params, gone)
    }

    /// The comments above a struct, or above one of its fields.
    fn docs(&self, s: &Struct, field: &str) -> String {
        let is_doc = |d: &&(String, String, Span)| d.0 == field && d.1.starts_with("///");
        let indent = if field.is_empty() { "" } else { "    " };
        s.docs.iter().filter(is_doc).map(|d| format!("{indent}{}\n", comment(&d.1))).collect()
    }

    fn struct_name(&self, full: &str) -> String {
        format!("{}_{}", self.name, short_name(full))
    }

    fn fields(&self, s: &Struct) -> &[Field] {
        match self.program.types.get(&Ty::Named(s.full.clone(), vec![])).map(|t| &t.kind) {
            Some(TypeKind::Struct(fields)) => fields,
            _ => &[],
        }
    }

    /// C has to know a struct before another one that has it as a field.
    fn in_order(&self) -> Vec<&Struct> {
        let mut out: Vec<&Struct> = Vec::new();
        self.structs.iter().for_each(|s| self.after_its_fields(s, &mut out));
        out
    }

    fn after_its_fields<'s>(&'s self, s: &'s Struct, out: &mut Vec<&'s Struct>) {
        if out.iter().any(|o| o.full == s.full) {
            return;
        }

        for f in self.fields(s) {
            let of = self.structs.iter().find(|o| matches!(&f.ty, Ty::Named(n, _) if *n == o.full));
            of.into_iter().for_each(|o| self.after_its_fields(o, out));
        }

        out.push(s);
    }

    /// `const pricing_Item *item`
    fn declared(&self, t: &Ty, name: &str) -> String {
        let ty = self.ty(t);
        let space = if ty.ends_with('*') { "" } else { " " };
        format!("{ty}{space}{name}")
    }

    fn ty(&self, t: &Ty) -> String {
        match t {
            Ty::Unit => "void".into(),
            Ty::Bool => "bool".into(),
            Ty::Int("usize") => "size_t".into(),
            Ty::Int("isize") => "ptrdiff_t".into(),
            Ty::Int(name) if name.starts_with('u') => format!("uint{}_t", &name[1..]),
            Ty::Int(name) => format!("int{}_t", &name[1..]),
            Ty::Float("f32") => "float".into(),
            Ty::Float(_) => "double".into(),
            Ty::Ptr(to, true) => self.declared(to, "*"),
            Ty::Ptr(to, false) if matches!(**to, Ty::Ptr(..)) => format!("{}const *", self.ty(to)),
            Ty::Ptr(to, false) => format!("const {}", self.declared(to, "*")),
            Ty::Named(n, _) => self.struct_name(n),
            t => unreachable!("`{t}` was refused"),
        }
    }
}

impl Struct {
    fn ty(&self) -> Ty {
        Ty::Named(self.full.clone(), vec![])
    }
    fn hidden(&self, library: &str) -> Hidden {
        Hidden { free: free(&format!("{library}_{}", short_name(&self.full))), ty: self.ty() }
    }
}

/// A constant as C writes it, or none if it has no such value.
pub(crate) fn constant(x: &Expr) -> Option<String> {
    Some(match (&x.kind, x.ty.strip()) {
        (Kind::Bool(is), _) => is.to_string(),
        (Kind::Str(text), _) => quoted(text),
        (Kind::Float(n), Ty::Float(of)) if n.is_finite() => {
            let n = format!("{n:?}{}", if *of == "f32" { "f" } else { "" });
            if n.starts_with('-') {
                format!("({n})")
            } else {
                n
            }
        }
        (kind @ (Kind::Int(_) | Kind::Limit(_)), Ty::Int(of)) if !of.ends_with("128") => {
            let (least, most) = int_range(of);
            let n = match kind {
                Kind::Int(n) => *n,
                Kind::Limit("MIN") => least,
                Kind::Limit("MAX") => most,
                _ => return None,
            };
            let bits = &of[1..];

            match *of {
                "usize" => format!("((size_t){n}u)"),
                "isize" if n == least => "PTRDIFF_MIN".into(),
                "isize" => format!("((ptrdiff_t){n})"),
                _ if of.starts_with('u') => format!("UINT{bits}_C({n})"),
                // C has no way to write the smallest: `-` is for the number after it.
                _ if n == least => format!("INT{bits}_MIN"),
                _ if n.is_negative() => format!("(-INT{bits}_C({}))", -n),
                _ => format!("INT{bits}_C({n})"),
            }
        }
        _ => return None,
    })
}

/// A text of C, with a 0 at its end.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");

    for c in text.chars() {
        match c {
            '\n' => out += "\\n",
            // Two `?` can start another character in C.
            '"' | '\\' | '?' => out.extend(['\\', c]),
            c if c.is_ascii_control() => out += &format!("\\{:03o}", c as u32),
            c => out.push(c),
        }
    }

    out + "\""
}

fn lines(docs: &[String], indent: &str) -> String {
    docs.iter().map(|line| format!("{indent}{}", comment(line))).collect::<Vec<_>>().join("\n")
}

/// In C, a `\` at the end of a line joins the next one to it.
fn comment(line: &str) -> String {
    line.trim_end().trim_end_matches('\\').trim_end().to_string()
}

/// This name, or one with `_` at its end if another parameter has it.
fn free_name(mut name: String, taken: &[String]) -> String {
    while taken.contains(&name) {
        name.push('_');
    }

    name
}

/// A name that isn't a word of C or C++.
fn word(name: &str) -> String {
    let is_taken = WORDS.split_whitespace().any(|w| w == name);
    format!("{name}{}", if is_taken { "_" } else { "" })
}

const WORDS: &str = "
    alignas alignof and and_eq asm auto bitand bitor bool break case catch char char8_t char16_t char32_t class
    compl concept const consteval constexpr constinit const_cast continue co_await co_return co_yield decltype
    default delete do double dynamic_cast else enum explicit export extern false float for friend goto if inline
    int long mutable namespace new noexcept not not_eq nullptr operator or or_eq private protected public register
    reinterpret_cast requires restrict return short signed sizeof static static_assert static_cast struct switch
    template this thread_local throw true try typedef typeid typename typeof union unsigned using virtual void
    volatile wchar_t while xor xor_eq NULL";
