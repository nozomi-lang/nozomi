//! `nozomi build --crate`: a Nozomi file as a crate that Rust code uses like
//! any other. What the `.nzi` next to it lists is what the crate has.
//!
//! The files are the same each time for the same source, wherever it is, so
//! they can be committed, and `--check` can compare them.

use crate::ast::{type_last_name, Attribute, File, ImplDef, Receiver, Span, Stmt, Type, ValParam};
use crate::build::{checked_crate, translate_with, BuildError};
use crate::check::{CheckError, Typed};
use crate::core::{Program, Ty};
use crate::json::quoted;
use crate::link::{embedded_std_files, short_name, Sources, WRITTEN_FOR_TYPES};
use crate::lower::{lower_listed, Listed, ListedAs};
use crate::packages::Packages;
use crate::rust::{print_crate, Export};
use crate::rust_crates::{
    dependencies, files_in_folders, find_manifest, text_in, version_in, Crates, CratesFor, Derives, RustTy, ITERATOR,
    TOKIO,
};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

pub mod c;

/// The files of a crate, and what `nozomi check` would say about the source.
pub struct Made {
    /// Where each file is in the folder of the crate, and what is in it.
    pub files: Vec<(&'static str, String)>,
    pub warnings: Vec<CheckError>,
    pub sources: Sources,
}

/// Each file says that a tool made it, so that nothing else is overwritten.
const MADE: &str = "Made by `nozomi build --crate";

/// The crate for the file `path`, to be written to the folder `out`. `work` is a folder
/// for what `rustc` needs to check it, and `nozomi` the version that makes it.
pub fn to_crate(path: &str, source: &str, out: &Path, work: &Path, nozomi: &str) -> Result<Made, BuildError> {
    let out = real(out);
    let name = crate_name(&out).map_err(BuildError::Tool)?;
    let nzi = Path::new(path).with_extension("nzi");
    let text = std::fs::read_to_string(&nzi).map_err(|e| BuildError::Tool(no_interface(path, &nzi, &e, "Rust")))?;
    let (docs, items) = listed_items(&nzi.to_string_lossy(), &text)?;
    let (exports, unlisted) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
    let lower = &|file: &'_ File, typed: Typed<'_>, crates: &'_ Crates| {
        let mut crates = crates.clone();
        unlisted.replace(unlisted_impls(&items, file));
        let listed = with_items(&items, file, &mut crates, &mut exports.borrow_mut())?;
        lower_listed(file, typed, &crates, &listed)
    };
    let t = translate_with(path, source, lower, false, None, CratesFor::Run)?;

    if let Some(library) = t.crates.c.first() {
        let message = format!("a crate for Rust can't use the C library `{}` yet", library.name);
        let help = Some("call it from Rust, and give the crate what it needs".to_string());
        let e = CheckError { help, ..CheckError::new("not-for-rust", &library.span, message) };
        return Err(BuildError::Program(vec![e], t.sources));
    }

    let kept = kept_borrows(&t.program);

    if !kept.is_empty() {
        return Err(BuildError::Program(kept, t.sources));
    }

    let exports = exports.take();

    if exports.is_empty() {
        let help = "write a `val` line for each function that Rust can call".to_string();
        let e = CheckError::new("not-for-rust", &(0..0), "nothing is listed for Rust here");
        let e = CheckError { help: Some(help), ..e };
        return Err(BuildError::Program(vec![e], Sources::of(&nzi.to_string_lossy(), &text)));
    }

    let shown = t.sources.renamed(|file| shown_path(Path::new(path), file));
    let head = format!("{MADE} {}`. Changes here are lost.", way_to_source(&out, Path::new(path)));
    let print = |copied: &_| print_crate(&t.program, &shown, copied, (&format!("// {head}"), &docs), &exports);
    let rust = checked_crate(&t, print, work).map_err(|e| lead_to_impls(e, &unlisted.take()))?;
    let files = rust.files();
    let parts: Vec<&str> = files.iter().map(|f| &*f.text).collect();
    let manifest = manifest(path, &head, &name, &out, &parts, nozomi).map_err(BuildError::Tool)?;
    let own = |part: &str| part.replace(&format!("::{TOKIO}::"), "::tokio::");
    let files = vec![
        ("Cargo.toml", manifest),
        ("src/lib.rs", parts[0].to_string()),
        ("src/nozomi.rs", own(parts[1])),
        ("src/runtime.rs", format!("// {head}\n\n{}", own(parts[2]))),
    ];
    Ok(Made { files, warnings: t.warnings, sources: t.sources })
}

impl Made {
    /// Write the crate, unless one of its files is somebody's own.
    pub fn write(&self, out: &Path) -> Result<(), String> {
        for (name, _) in &self.files {
            let path = out.join(name);

            if std::fs::read_to_string(&path).is_ok_and(|text| !text.lines().next().is_some_and(|l| l.contains(MADE))) {
                return Err(format!(
                    "`{}` isn't from `nozomi build --crate`, and would be lost: choose another folder for `-o`",
                    path.display()
                ));
            }
        }

        for (name, text) in &self.files {
            let path = out.join(name);
            // A file that stays as it is isn't new for Cargo.
            let is_same = std::fs::read_to_string(&path).is_ok_and(|there| there == *text);
            let write = || {
                std::fs::create_dir_all(path.parent().unwrap_or(out))?;
                std::fs::write(&path, text)
            };

            if !is_same {
                write().map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
            }
        }

        Ok(())
    }

    /// The first file in the folder that isn't as this crate has it, and who made that one if it was
    /// another Nozomi. A crate that two of them make alike is the same.
    pub fn first_difference(&self, out: &Path) -> Option<(PathBuf, Option<Maker>)> {
        // Git may have changed how its lines end.
        let read = |name: &str| std::fs::read_to_string(out.join(name)).ok().map(|text| text.replace("\r\n", "\n"));
        let is_same =
            |name: &str, text: &str| read(name).is_some_and(|there| without_maker(&there) == without_maker(text));
        let (name, _) = self.files.iter().find(|(name, text)| !is_same(name, text))?;
        let (own, _) = &self.files[0];
        let maker = read(own).map(|there| maker(&there)).filter(|there| *there != maker(&self.files[0].1));
        Some((out.join(name), maker))
    }
}

/// The version of the Nozomi that made a crate, unless that said nothing yet.
pub type Maker = Option<String>;

const MAKER: &str = "[package.metadata.nozomi]\nversion = ";

fn maker(manifest: &str) -> Maker {
    let (_, rest) = manifest.split_once(MAKER)?;
    Some(rest.lines().next()?.trim_matches('"').to_string())
}

fn without_maker(text: &str) -> String {
    let Some((before, rest)) = text.split_once(MAKER) else { return text.to_string() };
    before.to_string() + rest.split_once('\n').map_or("", |(_, rest)| rest)
}

/// Writes a Makefile-style depfile listing every `.nz`, `.nzi` and `package.toml` read, the
/// `package.lock`, and the files of the Rust crates that are in folders. Cargo takes one that doesn't
/// exist as changed each time.
pub fn write_depfile(depfile: &Path, target: &Path, path: &str, sources: Option<&Sources>) -> Result<(), String> {
    let mut deps = BTreeSet::new();
    let main_path = Path::new(path);
    deps.insert(real(main_path));

    let nzi = main_path.with_extension("nzi");
    if nzi.is_file() {
        deps.insert(real(&nzi));
    }

    if let Some(sources) = sources {
        let embedded: HashSet<String> = embedded_std_files().into_iter().map(|(p, _)| p).collect();
        let own_folder = folder_of(main_path);

        for (file, _, _) in sources.files() {
            let is_embedded = embedded.contains(file) && !Path::new(file).starts_with(&own_folder);

            if is_embedded || file == WRITTEN_FOR_TYPES {
                continue;
            }
            deps.insert(real(Path::new(file)));
        }
    }

    match Packages::of(main_path) {
        Ok(pkgs) => {
            deps.extend(files_in_folders(main_path, &pkgs.others()).iter().map(|file| real(file)));
            // `nozomi update` writes other versions there.
            let lock = find_manifest(main_path).map(|manifest| manifest.with_file_name("package.lock"));
            deps.extend(lock.filter(|lock| lock.is_file()).map(|lock| real(&lock)));

            for pkg in pkgs.all {
                deps.insert(real(&pkg.folder.join("package.toml")));
            }
        }
        Err(_) => {
            if let Some(manifest) = find_manifest(main_path) {
                deps.insert(real(&manifest));
            }
        }
    }

    let target = escape_dep(&real(target).to_string_lossy());
    let list: Vec<String> = deps.iter().map(|p| escape_dep(&p.to_string_lossy())).collect();
    let content = format!("{target}: {}\n", list.join(" "));

    if let Some(parent) = depfile.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
    }

    std::fs::write(depfile, content).map_err(|e| format!("cannot write `{}`: {e}", depfile.display()))
}

fn escape_dep(path: &str) -> String {
    let mut out = String::with_capacity(path.len());

    for c in path.chars() {
        match c {
            ' ' => out.push_str("\\ "),
            '#' => out.push_str("\\#"),
            '$' => out.push_str("$$"),
            c => out.push(c),
        }
    }

    out
}

fn no_interface(path: &str, nzi: &Path, e: &std::io::Error, who: &str) -> String {
    if e.kind() != std::io::ErrorKind::NotFound {
        return format!("cannot read `{}`: {e}", nzi.display());
    }

    let nzi = nzi.display();
    format!(
        "`{nzi}` has to list what {who} can use, and there is no such file\n  = help: \
         `nozomi interface --write {path}` makes one: remove what isn't for {who}"
    )
}

/// The name of a crate is that of its folder.
fn crate_name(out: &Path) -> Result<String, String> {
    let name = out.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let is_word = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');

    if is_word && name.starts_with(|c: char| c.is_ascii_alphabetic()) && crate::rust_crates::rust_word(&name) == name {
        return Ok(name);
    }

    Err(format!(
        "the crate gets the name of its folder, and `{name}` can't be one: \
         use letters, digits, `-` and `_`, as in `-o ../my-prices`"
    ))
}

// ------------------------------------------------------------- the interface

#[derive(Clone, PartialEq)]
enum What {
    Type,
    /// `struct Counter`, without its fields.
    Hidden,
    /// `type Id = distinct u32`
    Distinct,
    /// A constant is a function here, until the program says so.
    Part(ListedAs),
    /// `impl Rule for Limit`, with the name of another trait: the linker knows whose it is.
    OtherImpl(String),
    /// A method of a type: `impl Order { val total : &self -> u64 }`.
    Method {
        of: String,
        generics: Vec<String>,
        receiver: Option<Receiver>,
    },
}

/// The traits that Rust has too.
const TRAITS: [&str; 6] = ["Display", "Eq", "Ord", "Default", "Clone", "Drop"];

/// Help for an `impl` that Rust can't have.
const NO_METHODS: &str = "list functions that take the value: `val price : &Item -> u64`";

struct Item {
    name: String,
    generics: Vec<String>,
    what: What,
    span: Span,
    /// Comments and attributes: what they are above, which is empty for the item itself, their
    /// text in Rust, and where they are.
    attributes: Vec<(String, String, Span)>,
    /// The parameters that are a `&mut` function.
    changing: Vec<usize>,
}

fn refused(name: &str, span: &Span, why: &str, help: &str) -> CheckError {
    let message = format!("`{name}` can't be in a crate for Rust: {why}");
    CheckError { help: Some(help.into()), ..CheckError::new("not-for-rust", span, message) }
}

/// The comment at the start of the interface, and what it lists.
fn listed_items(file: &str, text: &str) -> Result<(Vec<String>, Vec<Item>), BuildError> {
    let (parsed, errors) = nozomi_syntax::parser::parse_file(text);
    let (mut items, mut wrong) = (Vec::new(), Vec::new());

    // The linker shows these with all the others.
    if !errors.is_empty() {
        return Ok((vec![], vec![]));
    }

    let one_type = "list one for the type that Rust needs";

    for item in parsed.items {
        let mut refuse = |name: &str, span: &Span, why: &str, help: &str| wrong.push(refused(name, span, why, help));

        let changing = if let Stmt::Val(v) = &item { changing(&v.params) } else { vec![] };
        let (name, generics, what, span, attributes) = match item {
            Stmt::Struct(s) if !s.generics.is_empty() && s.fields.is_empty() => {
                refuse(&s.name, &s.span, "it is generic and hides its fields", "write its fields in the `.nzi`");
                continue;
            }
            Stmt::Struct(s) if s.fields.is_empty() => (s.name, vec![], What::Hidden, s.span, s.attributes),
            Stmt::Struct(s) => (s.name, s.generics, What::Type, s.span, s.attributes),
            Stmt::Enum(e) => (e.name, e.generics, What::Type, e.span, e.attributes),
            Stmt::Type(t) if t.is_distinct && !t.generics.is_empty() => {
                refuse(&t.name, &t.span, "it is generic", one_type);
                continue;
            }
            Stmt::Type(t) if t.is_distinct => (t.name, vec![], What::Distinct, t.span, vec![]),
            Stmt::Val(v) if v.in_package => continue,
            Stmt::Val(v) => (v.name, vec![], What::Part(ListedAs::Fn), v.span, vec![]),
            Stmt::Trait(t) => {
                refuse(&t.name, &t.span, "it is a trait", "list functions for each type that Rust needs");
                continue;
            }
            Stmt::Impl(ImplDef { trait_name: Some(tr), ty, span, .. }) => {
                let (of, name) = (type_last_name(&ty).unwrap_or_default(), type_last_name(&tr).unwrap_or_default());
                let is_generic = matches!(&ty, Type::Path { args, .. } if !args.is_empty());

                if is_generic || name == ITERATOR {
                    let why = match is_generic {
                        true => format!("`{of}` has type parameters"),
                        false => "Rust can't go over it yet".into(),
                    };
                    let name = format!("impl {} for {}", crate::print::ty(&tr), crate::print::ty(&ty));
                    refuse(&name, &span, &why, NO_METHODS);
                    continue;
                }

                let what = match TRAITS.into_iter().find(|t| *t == name) {
                    Some(tr) => What::Part(ListedAs::Impl(tr)),
                    None => What::OtherImpl(name),
                };
                (of, vec![], what, span, vec![])
            }
            Stmt::Impl(i) => {
                let of = type_last_name(&i.ty).unwrap_or_default();
                let impl_generics: Option<Vec<String>> = match &i.ty {
                    Type::Path { args, .. } => args
                        .iter()
                        .map(|a| match a {
                            Type::Path { segments, args } if segments.len() == 1 && args.is_empty() => {
                                Some(segments[0].clone())
                            }
                            _ => None,
                        })
                        .collect(),
                    _ => None,
                };

                for member in i.items {
                    let Stmt::Val(v) = member else { continue };
                    if v.in_package {
                        continue;
                    }
                    let Some(generics) = impl_generics.as_ref() else {
                        let shown = format!("{}.{}", crate::print::ty(&i.ty), v.name);
                        refuse(&shown, &v.span, "its type is specialized", one_type);
                        continue;
                    };
                    if of.is_empty() {
                        let shown = format!("{}.{}", crate::print::ty(&i.ty), v.name);
                        refuse(&shown, &v.span, "its type isn't a named type", one_type);
                        continue;
                    }
                    if ["crate", "self", "super", "Self"].contains(&v.name.as_str()) {
                        refuse(
                            &format!("{of}.{}", v.name),
                            &v.span,
                            "Rust has another use for this name",
                            "give it another one",
                        );
                        continue;
                    }
                    let offset = usize::from(v.receiver.is_some());
                    let changing = self::changing(&v.params).into_iter().map(|idx| idx + offset).collect();
                    let attributes = docs_above(text, v.span.start)
                        .into_iter()
                        .map(|line| (String::new(), line, v.span.clone()))
                        .collect();
                    items.push(Item {
                        name: v.name,
                        generics: vec![],
                        what: What::Method { of: of.clone(), generics: generics.clone(), receiver: v.receiver },
                        span: v.span,
                        attributes,
                        changing,
                    });
                }

                continue;
            }
            Stmt::Mod { name, span } => {
                refuse(&name, &span, "it is a module", "list functions that call those of the module");
                continue;
            }
            _ => continue,
        };

        if ["crate", "self", "super", "Self"].contains(&name.as_str()) {
            refuse(&name, &span, "Rust has another use for this name", "give it another one");
            continue;
        }

        let attributes = match what {
            What::Type | What::Hidden => with_text(&attributes, text),
            _ => docs_above(text, span.start).into_iter().map(|line| (String::new(), line, span.clone())).collect(),
        };
        items.push(Item { name, generics, what, span, attributes, changing });
    }

    if !wrong.is_empty() {
        return Err(BuildError::Program(wrong, Sources::of(file, text)));
    }

    Ok((header(text), items))
}

fn changing(params: &[ValParam]) -> Vec<usize> {
    let is_changing = |t: &Type| matches!(t, Type::Ref { mutable: true, inner } if matches!(**inner, Type::Fn { .. }));
    (0..params.len()).filter(|&i| is_changing(&params[i].ty)).collect()
}

/// Rust can keep a value whose fields it doesn't see for as long as it wants, so there can't
/// be a borrow of an argument in it.
fn kept_borrows(p: &Program) -> Vec<CheckError> {
    let keeps = |t: &Ty| p.crates.inside(t).any(&|t| matches!(t, RustTy::Twin(t) if p.holds(t)));
    let mut wrong = Vec::new();

    for shown in p.all_listed() {
        let Some(f) = p.fns.iter().find(|f| f.name == shown.core) else { continue };
        // A function that is kept is refused already.
        let is_lent = |i: usize| matches!(&f.params[i].1, Ty::Ref(t) | Ty::RefMut(t) if !matches!(**t, Ty::Fn(..)));
        let given = f.lending.returned.iter().filter(|_| keeps(&f.ret)).copied();
        let kept = f.lending.kept.iter().filter(|k| keeps(&f.params[k.into].1)).map(|k| (k.from, k.inside));
        let mut all = given.chain(kept).filter(|&(i, inside)| is_lent(i) && !inside);

        if let Some((i, _)) = all.next() {
            let name = f.written.as_deref().unwrap_or(&f.name);
            let why = format!("a value that Rust can keep has a borrow of its argument `{}`", shown.params[i].0);
            wrong.push(refused(name, &shown.span, &why, "keep the value itself, or a copy made with `.clone`"));
        }
    }

    for shown in &p.listed {
        let functions =
            shown.params.iter().filter_map(|p| if let Ty::Fn(ts, _) = p.1.strip() { Some(ts) } else { None });

        if let Some(t) = functions.flatten().find(|t| keeps(t)) {
            let name = p.fns.iter().find(|f| f.name == shown.core).and_then(|f| f.written.as_deref());
            let why = format!("it calls a function with a `{}`, which has a function or a borrow in it", t.strip());
            wrong.push(refused(name.unwrap_or_default(), &shown.span, &why, "give Rust the value as a result instead"));
        }
    }

    wrong
}

/// Each `impl Default for Config` of the program that the interface doesn't list, for a trait that
/// Rust has too and a type that it lists: the type, and the trait.
fn unlisted_impls(items: &[Item], file: &File) -> Vec<(String, &'static str)> {
    let has = |of: &str, what: &dyn Fn(&What) -> bool| items.iter().any(|i| i.name == of && what(&i.what));
    let is_type = |what: &What| !matches!(what, What::Part(_) | What::OtherImpl(_) | What::Method { .. });
    let mut found = Vec::new();

    for item in &file.items {
        let Stmt::Impl(i) = item else { continue };
        let name = i.trait_name.as_ref().and_then(type_last_name);
        let Some(tr) = TRAITS.into_iter().find(|t| name.as_deref() == Some(*t)) else { continue };
        let of = type_last_name(&i.ty).unwrap_or_default();

        if has(&of, &is_type) && !has(&of, &|what| matches!(what, What::Part(ListedAs::Impl(t)) if *t == tr)) {
            found.push((of, tr));
        }
    }

    found
}

/// `rustc` misses an `impl` for a type of the crate. The program has it, and only the interface
/// doesn't say so.
fn lead_to_impls(e: BuildError, unlisted: &[(String, &'static str)]) -> BuildError {
    let BuildError::Program(mut errors, sources) = e else { return e };
    let misses = |e: &CheckError, (of, tr): &(String, &str)| {
        e.message.contains(&format!("`{of}: {tr}`")) || e.message.contains(&format!("`{of}` doesn't implement `{tr}`"))
    };

    if let Some((of, tr)) = unlisted.iter().find(|i| errors.iter().any(|e| misses(e, i))) {
        // The others about this type only come from it.
        errors.retain(|e| misses(e, &(of.clone(), tr)) || !e.message.contains(&format!("`{of}: ")));

        for e in errors.iter_mut().filter(|e| misses(e, &(of.clone(), tr))) {
            e.code = "not-for-rust";
            e.message = format!("Rust needs the `{tr}` of `{of}` here, and the interface doesn't list it");
            e.help = Some(format!("write `impl {tr} for {of}` in the `.nzi`"));
        }
    }

    BuildError::Program(errors, sources)
}

/// What the interface lists, by the names that the program has for it. Each type gets a
/// twin in Rust, as one with a Rust derive has.
fn with_items(
    items: &[Item],
    file: &File,
    crates: &mut Crates,
    exports: &mut Vec<Export>,
) -> Result<Listed, Vec<CheckError>> {
    // The first module is the file itself, with its text and then that of its interface.
    let interface = &file.interfaces[0];
    let start = interface.inside[1].start;
    let there = |span: &Span| span.start + start..span.end + start;
    let mut listed = Listed { file: interface.file.clone(), ..Listed::default() };
    let is_const = |name: &str| file.items.iter().any(|i| matches!(i, Stmt::Const { name: n, .. } if n == name));
    let deriving = |name: &str| {
        file.items.iter().find_map(|i| match i {
            Stmt::Struct(s) if s.name == name => Some(&s.deriving),
            Stmt::Enum(e) if e.name == name => Some(&e.deriving),
            _ => None,
        })
    };
    let not_shown = |of: &str| format!("`{}` doesn't show the type `{of}`", interface.file);
    crates.shows_error = !items.iter().any(|item| item.name == "Error");
    crates.lib_errors = std::mem::take(&mut crates.std_errors);
    crates.lib_errors.retain(|_, rust_name| !items.iter().any(|item| item.name == *rust_name));

    for item in items {
        let (name, span) = (item.name.clone(), there(&item.span));
        let is_type = |i: &Item| !matches!(i.what, What::Part(_) | What::OtherImpl(_) | What::Method { .. });
        let docs = || item.attributes.iter().map(|a| a.1.clone()).collect();
        let number = listed.parts.len();

        if let What::Method { of, generics, receiver } = &item.what {
            let file = &listed.file;
            if !items.iter().any(|i| i.name == *of && is_type(i)) {
                let why = not_shown(of);
                return Err(vec![refused(
                    &format!("{of}.{name}"),
                    &span,
                    &why,
                    &format!("write its fields in `{file}`"),
                )]);
            }
            let full_of =
                interface.types.keys().find(|full| short_name(full) == of).cloned().unwrap_or_else(|| of.clone());
            exports.push(Export::Method {
                of: full_of.clone(),
                generics: generics.clone(),
                name: name.clone(),
                receiver: *receiver,
                docs: docs(),
                number,
            });
            listed.changing.extend(item.changing.iter().map(|&i| (number, i)));
            listed.parts.push((name, ListedAs::Method(full_of), span));
            continue;
        }

        if let What::Part(ListedAs::Fn) = item.what {
            let (part, export) = match is_const(&name) {
                true => (ListedAs::Const, Export::Const { name: name.clone(), docs: docs(), number }),
                false => (ListedAs::Fn, Export::Fn { name: name.clone(), docs: docs(), number }),
            };
            exports.push(export);
            listed.changing.extend(item.changing.iter().map(|&i| (number, i)));
            listed.parts.push((name, part, span));
            continue;
        }

        let name = interface.types.keys().find(|full| short_name(full) == name).cloned().unwrap_or(name);

        if let What::OtherImpl(tr) = &item.what {
            let is_it = |full: &str| full.starts_with("Rust.") && short_name(full) == tr;

            let is_for_it = |of: &String| short_name(of) == item.name;
            let is_of_rust = crates.traits.iter().any(|(full, t)| is_it(full) && t.of.keys().any(is_for_it));
            let is_shown = items.iter().any(|i| i.name == item.name && is_type(i));

            let (why, help) = match (is_of_rust, is_shown) {
                // The type that Rust sees gets it with the code of the program.
                (true, true) => continue,
                (true, false) => (not_shown(&item.name), format!("write its fields in `{}`", listed.file)),
                (false, _) => ("Rust doesn't have this trait".into(), NO_METHODS.into()),
            };
            return Err(vec![refused(&format!("impl {tr} for {}", item.name), &span, &why, &help)]);
        }

        if let What::Part(ListedAs::Impl(tr)) = item.what {
            let (file, short) = (&listed.file, &item.name);
            let of = items.iter().find(|i| i.name == item.name && is_type(i)).map(|i| &i.what);

            let (why, help) = match (of, tr) {
                (None, _) => (not_shown(short), "write its fields in"),
                // The value in it is Nozomi's own, which does both.
                (Some(What::Hidden), "Clone" | "Drop") => continue,
                (_, "Clone") => ("Rust copies the fields that it sees itself".into(), "leave out its fields in"),
                (_, "Drop") => ("Rust would take the value apart".into(), "leave out its fields in"),
                _ => {
                    exports.push(Export::Impl { of: name.clone(), tr, number });
                    listed.parts.push((name, ListedAs::Impl(tr), span));
                    continue;
                }
            };
            return Err(vec![refused(&format!("impl {tr} for {short}"), &span, &why, &format!("{help} `{file}`"))]);
        }

        let known = crates.derives.remove(&name).map(|d| (d.paths, d.for_text, d.causes, d.functions));
        let (paths, for_text, causes, functions) = known.unwrap_or_default();
        let is_hidden = item.what == What::Hidden;

        if is_hidden && !paths.is_empty() {
            let why = "it hides its fields, and a Rust derive needs them";
            return Err(vec![refused(&item.name, &span, why, &format!("write its fields in `{}`", listed.file))]);
        }

        let mut attributes: HashMap<String, Vec<(String, Span)>> = HashMap::new();

        for (member, text, span) in &item.attributes {
            attributes.entry(member.clone()).or_default().push((text.clone(), there(span)));
        }

        let derives = Derives { paths, attributes, functions, for_text, causes, span: span.clone(), is_hidden };
        crates.derives.insert(name.clone(), derives);
        exports.push(Export::Type {
            name: name.clone(),
            generics: item.generics.clone(),
            is_distinct: item.what == What::Distinct,
        });
        listed.types.push((name.clone(), item.generics.clone(), span.clone()));

        // What Nozomi has without an `impl` in the `.nzi`, and Rust can't derive.
        let is_listed = |tr| items.iter().any(|i| i.name == item.name && i.what == What::Part(ListedAs::Impl(tr)));
        let derives = |tr: &str| deriving(&name).is_some_and(|all| all.iter().any(|d| d == tr));
        let is_ordered = is_listed("Ord") || derives("Ord");
        let needs_eq = is_ordered && !is_listed("Eq") && !derives("Eq");
        let needs_default = is_hidden && derives("Default");

        for tr in [("Eq", needs_eq), ("Default", needs_default)].into_iter().filter(|t| t.1).map(|t| t.0) {
            exports.push(Export::Impl { of: name.clone(), tr, number: listed.parts.len() });
            listed.parts.push((name.clone(), ListedAs::Impl(tr), span.clone()));
        }
    }

    Ok(listed)
}

/// What is above a type and its members, as Rust has it.
fn with_text(attributes: &[Attribute], text: &str) -> Vec<(String, String, Span)> {
    let mut out: Vec<(String, String, Span)> = Vec::new();

    for group in attributes.chunk_by(|a, b| a.is_doc && b.is_doc && a.member == b.member) {
        let lines: Vec<&str> = group.iter().map(|a| text[a.span.clone()].trim_end()).collect();
        let lines = if group[0].is_doc { as_docs(&lines) } else { lines.iter().map(|l| l.to_string()).collect() };
        out.extend(lines.into_iter().map(|line| (group[0].member.clone(), line, group[0].span.clone())));
    }

    out
}

/// The comment right above a place.
fn docs_above(text: &str, at: usize) -> Vec<String> {
    // A method has spaces in front.
    let above =
        text[..at].trim_end_matches(' ').lines().rev().map(str::trim).take_while(|line| line.starts_with("///"));
    let mut lines: Vec<&str> = above.collect();
    lines.reverse();
    as_docs(&lines)
}

/// The comment at the start of a file, with an empty line below it.
fn header(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().take_while(|line| line.starts_with("///")).collect();
    let is_alone = text.lines().nth(lines.len()).is_some_and(|next| next.trim().is_empty());

    if is_alone {
        as_docs(&lines)
    } else {
        vec![]
    }
}

/// Comments as Rust shows them. Code without a language is Rust's own there, so an
/// example in Nozomi says that it isn't.
fn as_docs(lines: &[&str]) -> Vec<String> {
    const EXAMPLE: &str = "     ";
    let (mut out, mut is_example, mut is_fenced, mut is_after_gap) = (Vec::new(), false, false, true);

    for (i, line) in lines.iter().enumerate() {
        let line = line.trim().trim_start_matches("///");
        let next = lines[i..].iter().map(|l| l.trim().trim_start_matches("///")).find(|l| !l.is_empty());
        let goes_on = next.is_some_and(|l| l.starts_with(EXAMPLE));

        if is_example && !goes_on {
            out.push("/// ```".to_string());
            is_example = false;
        } else if !is_example && !is_fenced && is_after_gap && line.starts_with(EXAMPLE) {
            out.push("/// ```text".to_string());
            is_example = true;
        }

        is_after_gap = line.is_empty();
        let line = if is_example { line.strip_prefix(&EXAMPLE[1..]).unwrap_or(line) } else { line };

        if line.trim_start().starts_with("```") && !is_example {
            is_fenced = !is_fenced;
            let is_bare = is_fenced && line.trim() == "```";
            out.push(format!("///{line}{}", if is_bare { "text" } else { "" }));
        } else {
            out.push(format!("///{line}"));
        }
    }

    if is_example {
        out.push("/// ```".to_string());
    }

    out
}

// ------------------------------------------------------------- the package

/// A path without `..` and links, also for a folder that isn't there yet.
fn real(path: &Path) -> PathBuf {
    if let Ok(path) = path.canonicalize() {
        return path;
    }

    let path = std::path::absolute(path).unwrap_or(path.to_path_buf());

    match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => real(folder).join(name),
        (Some(folder), None) => real(folder).parent().unwrap_or(folder).to_path_buf(),
        _ => path,
    }
}

/// The way from one folder to another, as Cargo writes it on every system.
pub fn way(from: &Path, to: &Path) -> String {
    let same = from.components().zip(to.components()).take_while(|(a, b)| a == b).count();
    let up = from.components().skip(same).map(|_| "..".to_string());
    let down = to.components().skip(same).map(|c| c.as_os_str().to_string_lossy().into_owned());
    up.chain(down).collect::<Vec<_>>().join("/")
}

/// The way from the crate to the file that it was made from. Without a folder that both are in, the way
/// would say where they are on this computer.
fn way_to_source(out: &Path, source: &Path) -> String {
    let (file, name) = (real(source), source.file_name().unwrap_or_default().to_string_lossy());
    let is_near =
        out.components().zip(file.components()).filter(|(a, b)| a == b).any(|(a, _)| matches!(a, Component::Normal(_)));
    if is_near {
        way(out, &file)
    } else {
        name.into_owned()
    }
}

/// What a panic says about a file: its place in its package, and not on this computer.
fn shown_path(program: &Path, file: &str) -> String {
    if embedded_std_files().iter().any(|(path, _)| path == file) && !Path::new(file).starts_with(folder_of(program)) {
        return file.to_string();
    }

    let own = find_manifest(program).map_or(folder_of(program), |m| folder_of(&m));
    let (own, path) = (real(&own), real(Path::new(file)));
    let home =
        find_manifest(&path).map(|m| real(&folder_of(&m))).filter(|home| *home != own && !path.starts_with(&own));
    let package = home.as_ref().and_then(|home| Some(format!("{}/", home.file_name()?.to_string_lossy())));
    format!("{}{}", package.unwrap_or_default(), way(&home.unwrap_or(own), &path))
}

fn folder_of(file: &Path) -> PathBuf {
    let folder = file.parent().unwrap_or(Path::new(""));
    if folder.as_os_str().is_empty() {
        ".".into()
    } else {
        folder.into()
    }
}

fn manifest(path: &str, head: &str, name: &str, out: &Path, code: &[&str], nozomi: &str) -> Result<String, String> {
    let mut version = "0.1.0".to_string();
    let mut about = String::new();
    let mut crates = String::new();

    if let Some(manifest) = find_manifest(Path::new(path)) {
        let text =
            std::fs::read_to_string(&manifest).map_err(|e| format!("cannot read `{}`: {e}", manifest.display()))?;
        version = version_in(&text).unwrap_or(version);
        // `cargo publish` asks for them.
        for (key, value) in ["description", "license", "repository"].map(|key| (key, text_in(&text, key))) {
            about.extend(value.map(|value| format!("{key} = {}\n", quoted(&value))));
        }

        let others = Packages::of(Path::new(path)).map_err(|((message, _), _)| message)?.others();
        let is_used = |name: &str| code.iter().any(|text| names_crate(text, name));
        crates = dependencies(&text, &folder_of(&manifest), &others, is_used, |folder| way(out, &real(folder)))?;
    }

    let tokio = tokio_of_runtime(code);
    let between = if crates.is_empty() || tokio.is_empty() { "" } else { "\n" };
    let crates = crates + between + &tokio;

    // No `rust-version`: Cargo would hold back each crate of the workspace for it, and the edition needs
    // that Rust anyway. The empty `[lints]` keeps those of the workspace out.
    Ok(format!(
        "# {head}\n[package]\nname = \"{name}\"\nversion = \"{version}\"\nedition = \"2024\"\n{about}\n\
         {MAKER}{}\n\n[lib]\ntest = false\ndoctest = false\n\n[lints]\n{}{crates}",
        quoted(nozomi),
        if crates.is_empty() { "" } else { "\n" }
    ))
}

/// The features of Tokio that the runtime needs. The crate may have a line of its own for `tokio`,
/// and Cargo adds up two of them only if one is for a target. This one is for each target.
fn tokio_of_runtime(code: &[&str]) -> String {
    let has = |name: &str| code.iter().any(|text| text.contains(&format!("::{TOKIO}::{name}")));

    if !has("") {
        return String::new();
    }

    let threads = if has("runtime::Builder") { "rt-multi-thread" } else { "rt" };
    let line = format!("tokio = {{ version = \"1\", features = [\"{threads}\", \"time\"] }}");
    format!("[target.'cfg(all())'.dependencies]\n{line}\n")
}

/// Does the code use this crate? A path starts with its name, and an attribute may have it
/// in a text, as `#[serde(with = "humantime_serde")]` does.
fn names_crate(code: &str, name: &str) -> bool {
    let name = name.replace('-', "_");
    let is_word = |c: char| c.is_alphanumeric() || c == '_';

    code.match_indices(&name).any(|(i, _)| {
        let (before, after) = (&code[..i], &code[i + name.len()..]);
        let line = before.rsplit('\n').next().unwrap_or_default().trim_start();
        let starts = before.ends_with("::") && !before[..before.len() - 2].ends_with(|c: char| is_word(c) || c == '>');
        let starts = starts
            || before.ends_with("::r#")
            || line.starts_with("#[")
            || after.starts_with("::") && line.starts_with("pub ");
        starts && !before.ends_with(is_word) && !after.starts_with(is_word)
    })
}
