//! `nozomi build --c`: a Nozomi file as a library for C, with a header. What the `.nzi`
//! next to it lists is what the header has.

use super::*;
use crate::ast::ValDef;
use crate::build::{c_library, with_c_libraries};
use crate::core::{Field, ListedFn, TypeKind};
use crate::rust::{print_for_c, ForC};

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

/// The library for the file `path`. `work` is a folder for what `rustc` makes.
pub fn to_c(path: &str, source: &str, work: &Path) -> Result<MadeForC, BuildError> {
    let name = library_name(path).map_err(BuildError::Tool)?;
    let nzi = Path::new(path).with_extension("nzi");
    let text = std::fs::read_to_string(&nzi).map_err(|e| BuildError::Tool(no_interface(path, &nzi, &e, "C")))?;
    let found = RefCell::new((Vec::new(), Vec::new()));
    let lower = &|file: &'_ File, typed: Typed<'_>, crates: &'_ Crates| {
        let (listed, functions, structs) = listed_for_c(&name, &text, file)?;
        let mut program = lower_listed(file, typed, crates, &listed)?;
        let is_listed = |t: &Ty| matches!(t, Ty::Named(n, _) if structs.iter().any(|s: &Struct| s.full == *n));
        program.types.iter_mut().filter(|t| is_listed(&t.ty)).for_each(|t| t.is_c = true);
        found.replace((functions, structs));
        Ok(program)
    };
    let t = with_c_libraries(translate_with(path, source, lower, false, None, CratesFor::Run)?)?;
    let (functions, structs) = found.take();

    if functions.is_empty() {
        let help = "write a `val` line for each function that C can call".to_string();
        let e = CheckError::new("not-for-c", &(0..0), "nothing is listed for C here");
        let e = CheckError { help: Some(help), ..e };
        return Err(BuildError::Program(vec![e], Sources::of(&nzi.to_string_lossy(), &text)));
    }

    let shown = t.sources.renamed(|file| shown_path(Path::new(path), file));
    let libraries = c_library(&t, |copied| print_for_c(&t.program, &shown, copied, &functions), work, &name)?;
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

/// `pricing` for `pricing.nz`: it starts every name in C.
fn library_name(path: &str) -> Result<String, String> {
    let name = Path::new(path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let is_word = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');

    if is_word && name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Ok(name);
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
}

type ForHeader = (Listed, Vec<ForC>, Vec<Struct>);

fn listed_for_c(library: &str, text: &str, file: &File) -> Result<ForHeader, Vec<CheckError>> {
    // The first module is the file itself, with its text and then that of its interface.
    let interface = &file.interfaces[0];
    let start = interface.inside[1].start;
    let there = |span: &Span| span.start + start..span.end + start;
    let mut listed = Listed { file: interface.file.clone(), is_for_c: true, ..Listed::default() };
    let (mut functions, mut structs, mut wrong) = (Vec::new(), Vec::new(), Vec::new());

    for item in nozomi_syntax::parser::parse_file(text).0.items {
        let mut refuse = |name: &str, span: &Span, why: &str, help: &str| {
            let message = format!("`{name}` can't be in a library for C: {why}");
            let e = CheckError::new("not-for-c", &there(span), message);
            wrong.push(CheckError { help: Some(help.into()), ..e });
        };
        let is_const = |name: &str| file.items.iter().any(|i| matches!(i, Stmt::Const { name: n, .. } if n == name));

        match item {
            Stmt::Struct(s) if !s.generics.is_empty() => {
                refuse(&s.name, &s.span, "it is generic", "list a struct for each type that C needs");
            }
            Stmt::Struct(s) if s.fields.is_empty() => {
                refuse(&s.name, &s.span, "it hides its fields", "write them in the `.nzi`");
            }
            Stmt::Struct(s) => {
                let full = interface.types.keys().find(|full| short_name(full) == s.name);
                let full = full.cloned().unwrap_or(s.name);
                listed.types.push((full.clone(), vec![], there(&s.span)));
                structs.push(Struct { full, docs: with_text(&s.attributes, text) });
            }
            Stmt::Val(v) if v.in_package => {}
            Stmt::Val(v) if is_const(&v.name) => {
                refuse(&v.name, &v.span, "it is a constant", "list a function that gives it");
            }
            Stmt::Val(v) => {
                let docs = docs_above(text, v.span.start);
                functions.push(ForC {
                    name: format!("{library}_{}", v.name),
                    docs,
                    borrowed: borrowed(&v),
                    number: listed.parts.len(),
                });
                listed.parts.push((v.name, ListedAs::Fn, there(&v.span)));
            }
            Stmt::Enum(e) => {
                let help = "leave it out, and give a number that stands for it, such as an `i32`";
                refuse(&e.name, &e.span, "C can't check that a value is one of its cases", help);
            }
            Stmt::Type(t) if t.is_distinct => {
                refuse(&t.name, &t.span, "C has no `distinct` types", "leave it out, and give what is in it");
            }
            Stmt::Trait(t) => refuse(&t.name, &t.span, "it is a trait", "list functions for each type that C needs"),
            Stmt::Impl(i) => {
                let shown = format!("impl {}", crate::print::ty(i.trait_name.as_ref().unwrap_or(&i.ty)));
                let help = "list functions that take the value: `val price : &Item -> u64`";
                refuse(&shown, &i.span, "C has no methods", help);
            }
            Stmt::Mod { name, span } => {
                refuse(&name, &span, "it is a module", "list functions that call those of the module");
            }
            _ => {}
        }
    }

    if wrong.is_empty() {
        Ok((listed, functions, structs))
    } else {
        Err(wrong)
    }
}

fn borrowed(v: &ValDef) -> Vec<bool> {
    v.params.iter().map(|p| matches!(p.ty, Type::Ref { .. })).collect()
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
            out += &format!("typedef struct {name} {name};\n");
        }

        for s in self.in_order() {
            out += &format!("\n{}struct {} {{\n", self.docs(s, ""), self.struct_name(&s.full));

            for f in self.fields(s) {
                out += &self.docs(s, &f.name);
                out += &format!("    {};\n", self.declared(&f.ty, &word(&f.name)));
            }

            out += "};\n";
        }

        for f in functions {
            let listed = &self.program.listed[f.number];
            let params = self.params(listed, &f.borrowed);
            let docs = f.docs.iter().map(|line| comment(line) + "\n").collect::<String>();
            out += &format!("\n{docs}{};\n", self.declared(&listed.ret, &format!("{}({params})", f.name)));
        }

        out + "\n#ifdef __cplusplus\n}\n#endif\n\n#endif\n"
    }

    /// `const pricing_Item *items, size_t items_len`
    fn params(&self, f: &ListedFn, borrowed: &[bool]) -> String {
        let mut names: Vec<String> = f.params.iter().map(|p| word(&p.0)).collect();
        let mut out = Vec::new();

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
                _ => (self.declared(t, &names[i]), false),
            };

            out.push(param);

            if has_length {
                names.push(free_name(format!("{}_len", names[i]), &names));
                out.push(format!("size_t {}", names[names.len() - 1]));
            }
        }

        if out.is_empty() {
            "void".into()
        } else {
            out.join(", ")
        }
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
