//! Modules: every file a program uses, joined into one `File`.
//!
//! `mod Order` in `main.nz` is the file `order.nz` next to it, and
//! `mod Pricing` in `order.nz` is `order/pricing.nz`. Each item of a module
//! gets its full name, `Order.ship`, and each use of it is rewritten to that
//! name, so the checker and the backends see one flat program. Items of the
//! main file keep their short names unless the language needs them too.
//!
//! `order.nzi` next to `order.nz` is the module's interface: what it
//! doesn't list is private. The types of a `val` line are copied onto the
//! function it describes, so nothing after this file knows about them.
//!
//! The standard library's Nozomi files are built into the compiler. A
//! program that doesn't use one doesn't pay for it.
//!
//! `use Shop.Order` reads the package `shop` that `package.toml` lists: its
//! `src/lib.nz` is a module `Shop`, and `src/lib.nzi` says what others can use.
//!
//! All the files' text is joined too: a `Span` is a range in the whole, and
//! `Sources::locate` turns it back into a file and a place in it.

pub(crate) mod each_expr;
mod examples;
mod moved_names;
mod near_names;
pub mod shared_names;
pub(crate) mod type_names;

use self::shared_names::Area;
use crate::ast::*;
use crate::c_libraries::CLibrary;
use crate::check::{reads_text, refs_stmt, way, CheckError, DERIVABLE, FROM_STR};
use crate::dyn_traits;
use crate::fix::{Applies, Edit, Fix};
pub use examples::has_examples;

use crate::packages::{self, Packages};
use crate::program::same_file;
use crate::rust_crates::{
    has_own_type, is_number, text_name, written_type, AlreadyRead, Crates, CratesFor, Derives, Found, Implemented,
    Importer, Own, Package, Problem, RustFamily, RustModule, RustTrait, RustTy, StdDocs, COW, EQ, FROM, INDEX,
    INDEX_MUT, NEG, NOT, RUST_DURATION,
};
use crate::steps::step;
use nozomi_syntax::lexer::{lex, TokenKind};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

const TEST: &str = "#[test]";

/// The standard library. Modules marked `true` need no `use`.
const STD: &[(&str, bool, &str, &str)] = &[
    ("Set", true, include_str!("../../../std/set.nz"), include_str!("../../../std/set.nzi")),
    ("Json", true, include_str!("../../../std/json.nz"), include_str!("../../../std/json.nzi")),
    ("Math", true, include_str!("../../../std/math.nz"), include_str!("../../../std/math.nzi")),
    ("Random", true, include_str!("../../../std/random.nz"), include_str!("../../../std/random.nzi")),
    ("Time", true, include_str!("../../../std/time.nz"), include_str!("../../../std/time.nzi")),
    ("Channel", true, include_str!("../../../std/channel.nz"), include_str!("../../../std/channel.nzi")),
    ("CoreChannel", true, include_str!("../../../std/core_channel.nz"), include_str!("../../../std/core_channel.nzi")),
    ("Mutex", true, include_str!("../../../std/mutex.nz"), include_str!("../../../std/mutex.nzi")),
    ("Net", true, include_str!("../../../std/net.nz"), include_str!("../../../std/net.nzi")),
    ("Fs", true, include_str!("../../../std/fs.nz"), include_str!("../../../std/fs.nzi")),
    ("Path", true, include_str!("../../../std/path.nz"), include_str!("../../../std/path.nzi")),
    ("Env", true, include_str!("../../../std/env.nz"), include_str!("../../../std/env.nzi")),
    ("Process", true, include_str!("../../../std/process.nz"), include_str!("../../../std/process.nzi")),
    ("C", false, include_str!("../../../std/c.nz"), include_str!("../../../std/c.nzi")),
    ("List", false, include_str!("../../../std/list.nz"), include_str!("../../../std/list.nzi")),
    ("Block", false, include_str!("../../../std/block.nz"), include_str!("../../../std/block.nzi")),
    ("Texts", false, include_str!("../../../std/texts.nz"), include_str!("../../../std/texts.nzi")),
    ("Pool", false, include_str!("../../../std/pool.nz"), include_str!("../../../std/pool.nzi")),
    ("Deque", false, include_str!("../../../std/deque.nz"), include_str!("../../../std/deque.nzi")),
    ("Heap", false, include_str!("../../../std/heap.nz"), include_str!("../../../std/heap.nzi")),
    ("SortedMap", false, include_str!("../../../std/sorted_map.nz"), include_str!("../../../std/sorted_map.nzi")),
    ("Test", false, include_str!("../../../std/test.nz"), include_str!("../../../std/test.nzi")),
    ("Verify", false, include_str!("../../../std/verify.nz"), include_str!("../../../std/verify.nzi")),
];
const HTTP: &str =
    "HTTP is a package: type `nozomi add http --git https://github.com/nozomi-lang/nozomi`, and then write `use Http`";

/// What a library module has for a `name` of other languages: words where another name isn't enough,
/// or its own name.
fn function_of_others(module: &str, name: &str) -> Option<(Option<&'static str>, Option<&'static str>)> {
    let own = |name| Some((None, Some(name)));
    let words = |words| Some((Some(words), None));

    match (module, name) {
        ("Fs", "list_dir" | "listdir" | "readdir" | "ls" | "list" | "entries") => own("read_dir"),
        ("Fs", "read_to_string" | "read_text" | "read_file" | "readFile" | "load") => own("read"),
        ("Fs", "write_text" | "write_file" | "writeFile" | "save") => own("write"),
        ("Fs", "mkdir" | "makedirs" | "create_dir" | "create_dir_all") => own("mkdir_all"),
        ("Fs", "delete" | "unlink" | "remove_file" | "rm") => own("remove"),
        ("Fs", "remove_dir_all" | "rmtree") => own("remove_all"),
        ("Fs", "move" | "mv") => own("rename"),
        ("Fs", "stat" | "size" | "file_size") => own("metadata"),
        ("Random", "pick" | "choice" | "choose" | "shuffle" | "sample") => {
            words("write `let mut rng = Random.rng`, and then `rng.pick &xs` or `rng.shuffle &mut xs`")
        }
        ("Random", "int" | "randint" | "rand_range" | "gen_range" | "random_range" | "range" | "integer" | "intn") => {
            words("`Random.below 6u32` gives a number from 0 to 5")
        }
        ("Random", "random" | "rand") => own("float"),
        ("Env", "getenv" | "var" | "lookup") => own("get"),
        ("Env", "argv") => own("args"),
        ("Env", "cwd" | "getcwd") => own("current_dir"),
        ("Process", "env") => words("`Env.get \"HOME\"` gives one as an Option, and `Env.vars` all of them"),
        ("Process", "args" | "argv") => words(
            "the parameters of `main` are the arguments: `let main path ~(top = 3) = …`. `Env.args` has them as texts",
        ),
        ("Process", "cwd") => words("write `Env.current_dir`"),
        ("Process", "spawn") => own("start"),
        ("Process", "call" | "exec" | "output") => own("run"),
        ("Json", "loads" | "load" | "decode" | "unmarshal" | "from_str" | "deserialize") => own("parse"),
        ("Json", "stringify" | "dumps" | "dump" | "encode" | "marshal" | "to_string" | "serialize") => {
            words("`value.to_text` gives the text of a `Json.Value`")
        }
        _ => None,
    }
}

/// The names of library modules that need no module before them.
const STD_NAMES: &[(&str, &str)] = &[
    ("secs", "Time"),
    ("millis", "Time"),
    ("micros", "Time"),
    ("nanos", "Time"),
    ("Duration", "Time"),
    ("Stopped", "Time"),
    ("Id", "Pool"),
    ("Gen", "Test"),
];
/// The type that `+` and `-` know as well as numbers.
pub const DURATION: &str = "Time.Duration";
pub fn is_duration(name: &str) -> bool {
    name == DURATION
}
pub const STOPPED: &str = "Time.Stopped";
/// Two of these have a `-`, which gives a `Duration`.
pub const INSTANT: &str = "Time.Instant";
/// A collection of the library, which `{:?}` shows as what is in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Collection {
    Set,
    SortedMap,
    /// A part of a `SortedMap`: its entries, in order.
    SortedNode,
    Deque,
    Heap,
    List,
}
/// Which one this type is. A program can have a `List` of its own, so its place counts.
pub fn collection(def: &StructDef, library: &[Span]) -> Option<Collection> {
    if !library.iter().any(|part| part.contains(&def.span.start)) {
        return None;
    }

    match def.name.strip_prefix("Nozomi.").unwrap_or(&def.name) {
        "Set" => Some(Collection::Set),
        "SortedMap" => Some(Collection::SortedMap),
        "SortedMap.Node" => Some(Collection::SortedNode),
        "Deque" => Some(Collection::Deque),
        "Heap" => Some(Collection::Heap),
        "List" => Some(Collection::List),
        _ => None,
    }
}
/// Methods the standard library adds to the built-in types. A file is read
/// when the program uses the name of one of its methods.
const STD_METHODS: &[(&str, &str)] = &[
    ("Vector", include_str!("../../../std/vector.nz")),
    ("String", include_str!("../../../std/string.nz")),
    ("Map", include_str!("../../../std/map.nz")),
    ("Option", include_str!("../../../std/option.nz")),
    ("Result", include_str!("../../../std/result.nz")),
];

/// The names of the methods in a file of `STD_METHODS`. Reading its lines is much faster than
/// parsing it, and most programs don't need most of these files.
fn method_names(text: &str) -> impl Iterator<Item = &str> {
    let methods = text.lines().filter_map(|line| {
        let line = line.strip_prefix("  ")?;
        line.strip_prefix("let ").or_else(|| line.strip_prefix("unsafe let "))
    });
    methods.filter_map(|rest| rest.split([' ', '<']).next())
}

/// What the compiler itself has, written down as a module would be.
const BUILT_IN: &[(&str, &str)] = &[
    ("Functions", include_str!("../../../std/types/functions.nzi")),
    ("Traits", include_str!("../../../std/types/traits.nzi")),
    ("Vector", include_str!("../../../std/types/vector.nzi")),
    ("String", include_str!("../../../std/types/string.nzi")),
    ("Map", include_str!("../../../std/types/map.nzi")),
    ("Option", include_str!("../../../std/types/option.nzi")),
    ("Result", include_str!("../../../std/types/result.nzi")),
    ("Range", include_str!("../../../std/types/range.nzi")),
    ("Integer", include_str!("../../../std/types/integer.nzi")),
    ("Float", include_str!("../../../std/types/float.nzi")),
    ("bool", include_str!("../../../std/types/bool.nzi")),
    ("char", include_str!("../../../std/types/char.nzi")),
    ("Lanes", include_str!("../../../std/types/lanes.nzi")),
    ("Atomic", include_str!("../../../std/types/atomic.nzi")),
    ("Task", include_str!("../../../std/types/task.nzi")),
    ("Io", include_str!("../../../std/types/io.nzi")),
    ("Ptr", include_str!("../../../std/types/ptr.nzi")),
];

/// Does its line in `BUILT_IN` say `ignorable val`?
pub fn is_ignorable(of: &str, name: &str) -> bool {
    static NAMES: LazyLock<HashSet<(&str, &str)>> = LazyLock::new(|| {
        let names = |(of, interface): &(&'static str, &'static str)| {
            let of = *of;
            let lines = interface.lines().filter_map(|line| line.trim_start().strip_prefix("ignorable val "));
            lines.filter_map(move |line| Some((of, line.split_once(' ')?.0))).collect::<Vec<_>>()
        };
        BUILT_IN.iter().flat_map(names).collect()
    });

    NAMES.contains(&(of, name))
}

/// Does its line in `BUILT_IN` say `self -> …`, and not `&self -> …`?
pub fn takes_itself(of: &str, name: &str) -> bool {
    let interface = BUILT_IN.iter().find(|t| t.0 == of).map_or("", |t| t.1);
    let mut signatures = interface.lines().filter_map(|line| after_val(line)?.split_once(" : "));
    signatures.any(|(own, takes)| own == name && takes.starts_with("self "))
}

/// A part of the library, for those who show all of it.
pub struct LibraryModule {
    pub name: &'static str,
    pub path: String,
    /// Must a program say `use Nozomi.Heap`?
    pub needs_use: bool,
    pub interface: &'static str,
}

/// The types that every program has, and then the modules.
pub fn library() -> Vec<LibraryModule> {
    let built_in = BUILT_IN.iter().map(|(name, interface)| LibraryModule {
        name,
        path: built_in_path(name),
        needs_use: false,
        interface,
    });
    let modules = STD.iter().map(|(name, is_known, _, interface)| {
        let path = format!("std/{}.nzi", snake(name));
        LibraryModule { name, path, needs_use: !is_known, interface }
    });
    built_in.chain(modules).collect()
}

pub fn library_modules() -> impl Iterator<Item = &'static str> {
    STD.iter().map(|m| m.0)
}

/// The source of the methods that the library adds to a built-in type.
pub fn library_methods(of: &str) -> Option<&'static str> {
    STD_METHODS.iter().find(|m| m.0 == of).map(|m| m.1)
}

/// What stands after the `val` of a line, which can have `ignorable` or `unsafe` before it.
fn after_val(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let line = ["ignorable ", "unsafe "].iter().find_map(|word| line.strip_prefix(word)).unwrap_or(line);
    line.strip_prefix("val ")
}

/// The names of all methods of a built-in type, also of those that this program doesn't use.
pub fn built_in_methods(of: &str) -> impl Iterator<Item = &'static str> {
    built_in(of, |takes| takes.contains("self"))
}

/// The same for its functions without `self`, such as `Map.new`.
fn built_in_functions(of: &str) -> impl Iterator<Item = &'static str> {
    built_in(of, |takes| takes.contains("->") && !takes.contains("self"))
}

fn built_in(of: &str, is_wanted: impl Fn(&str) -> bool) -> impl Iterator<Item = &'static str> {
    let interface = BUILT_IN.iter().find(|t| t.0 == of).map_or("", |t| t.1);
    let signatures = interface.lines().filter_map(|line| after_val(line)?.split_once(':'));
    signatures.filter(move |(_, takes)| is_wanted(takes)).filter_map(|(name, _)| name.split(['<', ' ']).next())
}

/// Does a method of a built-in type with this name give a Map, or whatever `of` is?
fn gives(of: &str, name: &str) -> bool {
    let lines = BUILT_IN.iter().flat_map(|t| t.1.lines());
    let mut signatures = lines.filter_map(|line| after_val(line)?.split_once(" : "));
    signatures.any(|(own, takes)| {
        let result = takes.rsplit("->").next().unwrap_or_default();
        own.split('<').next() == Some(name) && result.contains(of)
    })
}

/// Is this a method of integers or of numbers with a point?
pub fn is_method_of_numbers(name: &str) -> bool {
    ["Integer", "Float"].iter().any(|of| built_in_methods(of).any(|method| method == name))
}

/// The modules that need no `use`, and the names that need no module.
pub fn library_names() -> impl Iterator<Item = (&'static str, Option<&'static str>)> {
    let modules = STD.iter().filter(|m| m.1).map(|m| (m.0, None));
    modules.chain(STD_NAMES.iter().map(|n| (n.0, Some(n.1))))
}

/// Is this type in a module of the library?
pub fn is_of_library(ty: &str) -> bool {
    let module = ty.split('.').next().unwrap_or(ty);
    module == "Nozomi" || library_types(module).is_some()
}

/// The types and docs of a library module.
pub fn library_types(module: &str) -> Option<&'static str> {
    STD.iter().find(|m| m.0.eq_ignore_ascii_case(module)).map(|m| m.3)
}

/// What the compiler writes for the types of a file, such as the `Default` of a `deriving`. There is
/// no such file.
pub const WRITTEN_FOR_TYPES: &str = "std/written_for_types.nz";

/// Every embedded standard library source file as `(relative_path, content)`.
pub fn embedded_std_files() -> Vec<(String, &'static str)> {
    let mut out = Vec::new();

    for (name, _, nz, nzi) in STD {
        let base = snake(name);
        out.push((format!("std/{base}.nz"), *nz));
        out.push((format!("std/{base}.nzi"), *nzi));
    }

    for (name, nz) in STD_METHODS {
        out.push((format!("std/{}.nz", snake(name)), *nz));
    }

    for (_, path, nz) in CORE {
        out.push(((*path).to_string(), *nz));
    }

    out.extend(BUILT_IN.iter().map(|(name, nzi)| (built_in_path(name), *nzi)));
    out
}

fn built_in_path(name: &str) -> String {
    format!("std/types/{}.nzi", name.to_lowercase())
}

/// Where the library writes down a method that the compiler has itself: the file, its text, and the
/// name there.
pub fn built_in_line(of: &str, method: &str) -> Option<(String, &'static str, Span)> {
    let of = match of {
        of if crate::check::INTS.contains(&of) => "Integer",
        of if crate::check::FLOATS.contains(&of) => "Float",
        _ => of,
    };
    // A Range has the methods of a Vector too.
    let files = [of, if of == "Range" { "Vector" } else { of }];
    files.into_iter().find_map(|of| {
        let (name, text) = BUILT_IN.iter().find(|file| file.0 == of)?;
        let mut places = text.match_indices("val ").map(|(at, start)| at + start.len());
        let at = places.find(|at| {
            let rest = text[*at..].strip_prefix(method);
            let line = text[..*at].rfind('\n').map_or(0, |i| i + 1);
            ["  val ", "  ignorable val "].contains(&&text[line..*at])
                && rest.is_some_and(|rest| rest.starts_with([' ', '<']))
        })?;
        Some((built_in_path(name), *text, at..at + method.len()))
    })
}

/// What the library says about a method that the compiler has itself.
pub fn built_in_doc(of: &str, method: &str) -> Option<String> {
    let (_, text, at) = built_in_line(of, method)?;
    doc_above_line(text, at.start)
}

/// The first line of a type or trait that the compiler has itself, and what the library says about it.
pub fn built_in_type(name: &str) -> Option<(&'static str, String)> {
    BUILT_IN.iter().find_map(|(_, text)| {
        let mut places = text.match_indices(name).map(|(at, _)| at);
        let at = places.find(|at| {
            let line = text[..*at].rfind('\n').map_or(0, |i| i + 1);
            ["struct ", "enum ", "trait "].contains(&&text[line..*at])
                && !text[at + name.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
        })?;
        let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
        Some((text[line..].lines().next()?, doc_above_line(text, at)?))
    })
}

/// The `///` lines above the line that `at` is in.
pub fn doc_above_line(text: &str, at: usize) -> Option<String> {
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let above = text[..line].lines().rev().map(str::trim);
    let lines = above.take_while(|l| l.starts_with("///") || l.starts_with("#["));
    let mut lines: Vec<&str> = lines.filter_map(|l| l.strip_prefix("///")).collect();
    lines.iter_mut().for_each(|l| *l = l.strip_prefix(' ').unwrap_or(l));
    lines.reverse();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[derive(Clone)]
pub struct Source {
    pub path: String,
    start: usize,
    end: usize,
}

/// The text of every file.
#[derive(Default, Clone)]
pub struct Sources {
    text: String,
    files: Vec<Source>,
    /// Where each line of `text` starts.
    lines: Vec<usize>,
}

/// For each file, the short names it has for types.
#[derive(Default)]
pub struct Names(Vec<(Span, HashMap<String, String>)>);

impl Names {
    /// What the file at `at` calls the type `full`.
    pub fn of(&self, at: &Span, full: &str) -> Option<String> {
        self.0.iter().find(|(file, _)| file.contains(&at.start))?.1.get(full).cloned()
    }
}

impl Sources {
    /// A single file.
    pub fn of(path: &str, text: &str) -> Sources {
        let mut sources = Sources::default();
        sources.add(path.to_string(), text);
        sources
    }

    /// The same files with other names.
    pub fn renamed(&self, name: impl Fn(&str) -> String) -> Sources {
        let mut sources = self.clone();
        sources.files.iter_mut().for_each(|f| f.path = name(&f.path));
        sources
    }

    fn add(&mut self, path: String, text: &str) -> usize {
        let start = self.text.len();
        self.text.push_str(text);
        self.files.push(Source { path, start, end: self.text.len() });
        // So that the end of one file isn't the start of the next.
        self.text.push('\n');
        self.lines.push(start);
        self.lines.extend(text.match_indices('\n').map(|(at, _)| start + at + 1));
        start
    }
    fn file(&self, offset: usize) -> &Source {
        let after = self.files.partition_point(|f| f.start <= offset);
        &self.files[after.saturating_sub(1)]
    }
    /// The file a span is in, its text, and the span in that text.
    pub fn locate(&self, span: &Span) -> (&str, &str, Span) {
        let f = self.file(span.start);
        let end = span.end.clamp(span.start, f.end.max(span.start));
        (&f.path, &self.text[f.start..f.end], span.start - f.start..end - f.start)
    }
    pub fn text(&self, span: &Span) -> &str {
        &self.text[span.clone()]
    }
    /// All files, one after another, as spans count.
    pub fn whole(&self) -> &str {
        &self.text
    }
    /// Every file in `Sources` with its path, text and range in `whole()`.
    pub fn files(&self) -> impl Iterator<Item = (&str, &str, Span)> {
        self.files.iter().map(|f| (f.path.as_str(), &self.text[f.start..f.end], f.start..f.end))
    }
    /// With the end of its line, if there is nothing else on it.
    fn line_of(&self, span: &Span) -> Span {
        let is_alone = self.text[..span.start].ends_with('\n') && self.text[span.end..].starts_with('\n');
        span.start..span.end + (is_alone || span.start == 0) as usize
    }
    /// `order.nz:3:5`
    pub fn place(&self, span: &Span) -> String {
        let (path, line, column) = self.line_and_column(span);
        format!("{path}:{line}:{column}")
    }
    /// The file that a span is in, and where it starts there. Both numbers start with 1.
    pub fn line_and_column(&self, span: &Span) -> (&str, usize, usize) {
        let f = self.file(span.start);
        let at = span.start.min(f.end);
        let line_of = |at: usize| self.lines.partition_point(|start| *start <= at);
        let line = line_of(at);
        (&f.path, line - line_of(f.start) + 1, at - self.lines[line - 1] + 1)
    }
    /// Is there nothing in this line of the file that a span is in? It can be after the last one.
    pub fn is_empty_line(&self, span: &Span, line: usize) -> bool {
        let f = self.file(span.start);
        let first = self.lines.partition_point(|start| *start <= f.start);
        let start = |n: usize| self.lines.get(n).copied().unwrap_or(f.end).min(f.end);
        self.text[start(first + line - 2)..start(first + line - 1)].trim().is_empty()
    }
    /// The line and column of an offset in its file, as `report::line_and_column` finds them, but
    /// without reading all that comes before it.
    pub fn position(&self, offset: usize) -> (usize, usize) {
        let (_, line, bytes) = self.line_and_column(&(offset..offset));
        let at = offset.min(self.file(offset).end);
        let starts = |b: &&u8| !matches!(b, 0x80..=0xBF);
        (line, self.text.as_bytes()[at + 1 - bytes..at].iter().filter(starts).count() + 1)
    }
    /// The line that an offset is in, without its end.
    pub fn line(&self, offset: usize) -> &str {
        let (_, _, bytes) = self.line_and_column(&(offset..offset));
        let end = self.file(offset).end;
        self.text[offset.min(end) + 1 - bytes..end].lines().next().unwrap_or("")
    }
}

/// What a `use` line resolved to.
#[derive(Clone, Debug)]
pub enum UseTarget {
    Module(Span),
    Item(String),
    /// A module or a trait of a Rust crate, which has no place in the program: `Rust.tokio.sync`.
    RustModule(String),
}

/// Names imported or declared as submodules in one module.
#[derive(Clone, Debug)]
pub struct ModuleScope {
    pub name: String,
    pub range: Span,
    pub interface_range: Option<Span>,
    pub uses: HashMap<String, UseTarget>,
    pub mods: HashMap<String, Span>,
}

/// A program: its items, and the text they came from.
pub struct Linked {
    pub file: File,
    pub sources: Sources,
    pub errors: Vec<CheckError>,
    pub names: Names,
    /// The Rust crates it uses.
    pub crates: Crates,
    pub warnings: Vec<CheckError>,
    /// Implementation span (`.nz`) -> interface declaration span (`.nzi`).
    pub interface_spans: HashMap<Span, Span>,
    /// `mod Foo` span -> target module start span.
    pub mod_targets: Vec<(Span, Span)>,
    /// `use ...` span -> target module or full item name.
    pub use_targets: Vec<(Span, UseTarget)>,
    /// Per-module imports and submodules.
    pub module_scopes: Vec<ModuleScope>,
    /// The parts of the library that only a built program needs: the interpreter has its
    /// own Vector, Map and String.
    pub only_built: Vec<Span>,
    /// To link it again with an edit.
    pub read: AlreadyRead,
    /// The program uses crates or Rust's library, which weren't looked at.
    left_out_crates: bool,
    /// It uses crates.
    uses_crates: bool,
}

/// The type `nozomi build` uses for `Map`. `nozomi run` has its own.
pub const CORE_MAP: &str = "Nozomi.Core.Map";
/// The same for `Vector`.
pub const CORE_VECTOR: &str = "Nozomi.Core.Vector";
/// The same for `String`.
pub const CORE_STRING: &str = "Nozomi.Core.String";
/// The type that holds memory for the others. The second name is for programs
/// that have a `Block` of their own.
pub const BLOCK: [&str; 2] = ["Block", "Nozomi.Block"];
/// The same for the library's `Mutex`.
pub const MUTEX: [&str; 2] = ["Mutex", "Nozomi.Mutex"];
/// A program can have a `Mutex` of its own, but only the library has one with a `Block`.
pub fn is_mutex(t: &crate::core::TypeDef) -> bool {
    use crate::core::{Ty, TypeKind};
    let is_block = |t: &Ty| matches!(t, Ty::Named(n, _) if owns_items(n));
    let has_block = matches!(&t.kind, TypeKind::Struct(fields) if fields.first().is_some_and(|f| is_block(&f.ty)));
    matches!(&t.ty, Ty::Named(n, _) if MUTEX.contains(&n.as_str())) && has_block && t.drop.is_some()
}
/// Does this type of the library own what its pointers lead to? Then threads
/// can share it if they can share its items.
pub fn owns_items(name: &str) -> bool {
    BLOCK.contains(&name)
}
const CORE: &[(&str, &str, &str)] = &[
    ("Nozomi.Core.NonZeroU32", "std/core/non_zero_u32.nz", include_str!("../../../std/core/non_zero_u32.nz")),
    ("Nozomi.Core.Eight", "std/core/eight.nz", include_str!("../../../std/core/eight.nz")),
    ("Nozomi.Core.Table", "std/core/table.nz", include_str!("../../../std/core/table.nz")),
    ("Nozomi.Core.Entries", "std/core/entries.nz", include_str!("../../../std/core/entries.nz")),
    (CORE_MAP, "std/core/map.nz", include_str!("../../../std/core/map.nz")),
    (CORE_VECTOR, "std/core/vector.nz", include_str!("../../../std/core/vector.nz")),
    (CORE_STRING, "std/core/string.nz", include_str!("../../../std/core/string.nz")),
];
/// Is this type in a file of `std/core` whose methods are compiled once, under
/// names the runtime knows? A Map has its own copy for each type.
pub fn is_single(name: &str) -> bool {
    [CORE_VECTOR, CORE_STRING].iter().any(|c| name.starts_with(c))
}
/// The module of `std/core` that has something with this full name.
pub fn core_file_of(name: &str) -> Option<&'static str> {
    core_files().filter(|_| name.starts_with("Nozomi.Core.")).find(|file| name.starts_with(file))
}
/// A module of `std/core`, and those that it uses.
pub fn core_files_used_by(file: &'static str) -> HashSet<&'static str> {
    let mut found: HashSet<&'static str> = [file].into_iter().collect();
    let mut open = vec![file];

    while let Some(file) = open.pop() {
        let (.., text) = CORE.iter().find(|c| c.0 == file).expect("a module of `std/core`");
        let lines = text.lines().map_while(|line| line.strip_prefix("use "));
        open.extend(lines.filter_map(core_file_of).filter(|used| found.insert(used)));
    }

    found
}
/// The modules of `std/core`, which only the library itself can name.
pub fn core_files() -> impl Iterator<Item = &'static str> {
    CORE.iter().map(|c| c.0)
}

/// `let size = 3` outside of all functions becomes `const size = 3`.
fn as_const(s: &Stmt) -> Option<Edit> {
    let Stmt::Let { pat, else_: None, span, .. } = s else { return None };
    let is_name = matches!(&pat.kind, PatKind::Bind { mutable: false, .. });
    is_name.then(|| Edit { span: span.start..span.start + "let".len(), new: "const".into(), from: None, after: None })
}

pub fn syntax_error(e: nozomi_syntax::tree::ParseError) -> CheckError {
    let edits: Vec<Edit> = e.edits.into_iter().map(|(span, new)| Edit { span, new, from: None, after: None }).collect();
    let applies = if edits.iter().any(|e| e.new == "||") { Applies::Maybe } else { Applies::Machine };
    let fix = (!edits.is_empty()).then_some(Fix { applies, edits });
    CheckError { help: e.help, fix, ..CheckError::new("syntax", &e.range, e.message) }
}

/// A function without parameters.
fn function(name: &str, body: Expr) -> FnDef {
    FnDef {
        is_unsafe: false,
        is_async: false,
        name: name.into(),
        generics: vec![],
        receiver: None,
        unit_param: true,
        params: vec![],
        ret: None,
        span: body.span.clone(),
        body,
        bounds: vec![],
        listed_self: None,
        is_ignorable: false,
        walks: vec![],
        docs: vec![],
        is_c: false,
        is_const: false,
    }
}

/// The path of a program that is an expression from the command line. With `:` or `:?` after
/// it, the program prints what its last line gives, as `#{x}` or `#{x:?}` does. Without them
/// nothing uses it.
pub const EVAL: &str = "<eval>";

fn use_last(items: &mut [Stmt], spec: &str) {
    let Some(last) = items.last_mut() else { return };
    let Stmt::Expr(value) = last else { return };
    let (span, end) = (value.span.clone(), value.span.end..value.span.end);
    let expr = |kind| Expr { kind, span: end.clone() };
    let value = std::mem::replace(value, expr(ExprKind::Unit));

    *last = match spec.strip_prefix(':') {
        Some(spec) => {
            let spec = (!spec.is_empty()).then(|| spec.to_string());
            let text = expr(ExprKind::Str(vec![StrPart::Hole { expr: value, spec }]));
            let print = Box::new(expr(ExprKind::Name("print".into())));
            Stmt::Expr(expr(ExprKind::Call(print, vec![Arg { label: None, value: text }])))
        }
        None => Stmt::Let { pat: Pat { kind: PatKind::Wild, span: end }, ty: None, value, else_: None, span },
    };
}

/// The value of the last line, if nothing uses it.
pub(crate) fn last_value(main: &FnDef) -> Option<&Expr> {
    let ExprKind::Block(statements) = &main.body.kind else { return None };

    match statements.last()? {
        Stmt::Let { pat, value, .. } if pat.span.is_empty() => Some(value),
        _ => None,
    }
}

/// Which modules of `std/core` a program gets, besides those that the library uses.
#[derive(Clone, Copy, PartialEq)]
pub enum Core {
    None,
    /// Those that it seems to need. Lowering says so if one is missing.
    Guessed,
    All,
}

/// Read a program that starts at the file `path`.
pub fn link(path: &str, source: &str) -> Linked {
    link_with(path, source, Core::None, false, &[], CratesFor::Run, AlreadyRead::default())
}
/// The same, and the examples of its docs are tests.
pub fn link_tests(path: &str, source: &str) -> Linked {
    link_with(path, source, Core::None, true, &[], CratesFor::Run, AlreadyRead::default())
}
/// With the parts of the library that only a built program needs.
/// `edited` is the path and text of a module that isn't as the disk has it, or `NOT_THERE`.
pub fn link_for_build(
    path: &str,
    source: &str,
    with_examples: bool,
    edited: Option<(&str, &str)>,
    crates_for: CratesFor,
) -> Linked {
    link_with_core(path, source, with_examples, edited, crates_for, Core::All)
}

/// The same, with only a part of `std/core`.
pub fn link_with_core(
    path: &str,
    source: &str,
    with_examples: bool,
    edited: Option<(&str, &str)>,
    crates_for: CratesFor,
    core: Core,
) -> Linked {
    let edited: Vec<(String, String)> = edited.into_iter().map(|(p, t)| (p.to_string(), t.to_string())).collect();
    link_with(path, source, core, with_examples, &edited, crates_for, AlreadyRead::default())
}

/// The same for a program that was linked before, with edits: `read` is from then.
pub fn link_edited(
    path: &str,
    source: &str,
    with_examples: bool,
    edited: &[(String, String)],
    crates_for: CratesFor,
    read: AlreadyRead,
) -> Linked {
    link_with(path, source, Core::All, with_examples, edited, crates_for, read)
}

/// The text of an edited file that counts as if it didn't exist.
pub const NOT_THERE: &str = "\0";

/// Like `link_for_build`, reading any number of unsaved `.nz` and `.nzi` files
/// from memory (`open`) instead of disk.
pub fn link_with_open(path: &str, source: &str, open: &[(String, String)]) -> Linked {
    link_with(path, source, Core::All, false, open, CratesFor::Run, AlreadyRead::default())
}
pub(crate) fn link_with(
    path: &str,
    source: &str,
    core: Core,
    with_examples: bool,
    edited: &[(String, String)],
    crates_for: CratesFor,
    read: AlreadyRead,
) -> Linked {
    // To build the crates for the first time can take minutes. Errors that need none come before.
    let is_new = read.package.is_none() && Package::is_new(Path::new(path), &crates_for);
    let mut read = (!is_new).then_some(read);

    // The first time, nothing is known about the crates. Each round finds out more, and the
    // last one knows all that it asks for.
    loop {
        let mut linked = link_once(path, source, core, with_examples, edited, &crates_for, read);

        if linked.left_out_crates {
            if !linked.errors.is_empty() {
                return linked;
            }

            read = Some(AlreadyRead::nothing(linked.uses_crates));
            continue;
        }

        if !linked.read.package.as_ref().is_some_and(Package::wants) {
            if linked.errors.is_empty() && !linked.file.shared_names.is_empty() {
                shared_names::choose(&mut linked.file);
            }

            linked.read.package.iter_mut().for_each(Package::unlock);
            return linked;
        }

        let package = linked.read.package.and_then(Package::read_wanted);
        read = Some(AlreadyRead::of(package));
    }
}
/// `regex` of `Rust.regex.Regex`
fn crate_of(path: &str) -> &str {
    path.split('.').nth(1).unwrap_or_default()
}

/// The errors that a look at the crates can't change: those from before the names were looked up,
/// and those that no name of a crate can be the reason for.
fn certain(errors: &[CheckError], loaded: usize) -> Vec<CheckError> {
    let (before, after) = errors.split_at(loaded);
    let after = after.iter().filter(|e| !matches!(e.code, "rust-crate" | "type-mismatch" | "duplicate-name"));
    before.iter().chain(after).cloned().collect()
}
fn link_once(
    path: &str,
    source: &str,
    core: Core,
    with_examples: bool,
    edited: &[(String, String)],
    crates_for: &CratesFor,
    read: Option<AlreadyRead>,
) -> Linked {
    let (edited, crates_for) = (edited.to_vec(), crates_for.clone());
    let (without_crates, read) = (read.is_none(), read.unwrap_or_default());
    let program = path.to_string();
    let mut l = Linker { program, with_examples, edited, crates_for, read, without_crates, ..Linker::default() };
    let dir = Path::new(path).parent().unwrap_or(Path::new("")).to_path_buf();
    // What the rest of a library's own package sees of it, or a crate for Rust shows.
    let interface = l.interface(Path::new(path), &(0..0));
    let shown = path.strip_prefix(EVAL);
    let name = if shown.is_some() { EVAL } else { path };
    let main = l.add("", name.to_string(), source, dir, Some(0), interface);

    if let Some(spec) = shown {
        use_last(&mut l.modules[main].items, spec);
    }

    if core == Core::All {
        for (name, path, text) in CORE {
            l.add(name, path.to_string(), text, PathBuf::new(), None, None);
        }
    }

    l.load_mods(main);
    let loaded = l.errors.len();
    let mut guesses_core = core == Core::Guessed;
    // Resolving a name can bring in a library module, so the list grows.
    let mut i = 0;

    while i < l.modules.len() {
        l.resolve_module(i);
        i += 1;

        if i == l.modules.len() {
            l.add_std_methods();
        }

        if i == l.modules.len() && std::mem::take(&mut guesses_core) {
            l.add_core();
        }
    }

    if let Some(span) = l.gives_futures.take() {
        l.load_crates(&span);
    }

    let certain = l.left_out_crates.then(|| certain(&l.errors, loaded));
    let mut items = Vec::new();

    for m in l.modules.iter_mut().skip(1) {
        items.append(&mut m.items);
    }

    items.append(&mut l.modules[main].items);
    sort_constants(&mut items);
    read_from_text(&items, &mut l.derives);
    let is_std = |span: &Span| l.modules.iter().any(|m| m.std() && m.range.contains(&span.start));
    let own = Own {
        methods: own_methods(&items),
        derives: &l.derives,
        copied: copied_structs(&items),
        iterators: iterators(&items, is_std),
    };
    let mut imported = l.rust.take().map(|rust| rust.finish(&l.members, &own)).unwrap_or_default();

    for (span, problem) in std::mem::take(&mut imported.problems) {
        l.rust_error(&span, problem);
    }

    // Nothing asked for the crates.
    if imported.read.package.is_none() {
        imported.read = std::mem::take(&mut l.read);
    }

    imported.crates.libraries.c = std::mem::take(&mut l.c_libraries);
    imported.crates.set = l.loaded_std.get("Set").map(|i| l.modules[*i].name.clone());
    imported.crates.sorted_map = l.loaded_std.get("SortedMap").map(|i| l.modules[*i].name.clone());

    for (module, item, rust_name) in [
        ("Net", "Error", "NetError"),
        ("Json", "Problem", "JsonProblem"),
        ("Process", "Error", "ProcessError"),
        ("Channel", "Error", "ChannelError"),
        ("Time", "Stopped", "Stopped"),
        ("Verify", "Problem", "VerifyProblem"),
    ] {
        if let Some(&i) = l.loaded_std.get(module) {
            let full = format!("{}.{item}", l.modules[i].name);
            imported.crates.std_errors.insert(full, rust_name.into());
        }
    }
    note_causes(&items, &imported.asked, &mut l.derives);
    imported.crates.derives = std::mem::take(&mut l.derives);
    items.splice(..0, imported.items);
    l.warnings.append(&mut imported.warnings);
    let interfaces = l.interfaces();
    let only_built = l.only_built();
    let library =
        l.modules.iter().filter(|m| m.std()).flat_map(Module::ranges).chain(l.written_for_types.clone()).collect();
    let other_packages =
        l.modules.iter().filter(|m| m.package.is_some_and(|p| p > 0)).flat_map(Module::ranges).collect();
    let own = l.modules.iter().filter(|m| !m.std() && m.package.is_none_or(|p| p == 0)).flat_map(Module::ranges);
    let mut short_comments: Vec<_> =
        own.flat_map(|file| crate::lint::short_comments(l.sources.whole(), &file)).collect();
    short_comments.sort_by_key(|c| c.start);
    type_names::order_includes_equality(&mut items);
    type_names::take_over_traits(&mut items);
    l.script(&mut items);

    if l.has_long_some {
        shorten_some(&mut items);
    }

    match dyn_traits::impls(&items, &l.dyns) {
        Ok(impls) => items.extend(impls),
        Err(errors) => l.errors.extend(errors),
    }

    let (refused, unnamed, shapes) = (imported.refused, imported.unnamed, imported.shapes);
    let rust_traits = imported.asked;
    let file_of = |at: &usize| l.modules.iter().flat_map(Module::ranges).find(|file| file.contains(at));
    let trait_files: HashMap<&String, Vec<Span>> =
        imported.crates.trait_uses.iter().map(|(tr, uses)| (tr, uses.iter().filter_map(file_of).collect())).collect();
    let trait_methods = imported.crates.trait_methods.iter().map(|(name, about)| {
        let files = trait_files.get(&about.name).cloned().unwrap_or_default();
        let shown = format!("Rust.{}", about.name.replace("::", "."));
        (name.clone(), TraitMethod { name: shown, files, ..about.clone() })
    });
    let trait_methods = trait_methods.collect();
    let areas = l.areas();
    let (shared_names, trait_files) = shared_names::separate(&mut items, &areas, &trait_methods, &mut l.errors);
    l.errors = certain.unwrap_or(l.errors);
    crate::fix::find_types(&mut l.errors, &l.sources);
    l.errors.sort_by_key(|e| e.span.start);
    let signatures = |(tr, about): (&String, &RustTrait)| {
        let shown = |(name, text): (&String, &[String; 2])| (format!("{tr}.{name}"), text.clone());
        about.shown.iter().map(shown).collect::<Vec<_>>()
    };
    let rust_signatures =
        imported.crates.traits.iter().filter(|t| t.0.starts_with("Rust.")).flat_map(signatures).collect();
    let tests = l.modules.iter().flat_map(|m| m.tests.iter().map(|t| Test { name: m.full(&t.name), ..t.clone() }));
    let mut tests: Vec<Test> = tests.collect();
    tests.sort_by_key(|t| t.span.start);
    let aliased = std::mem::take(&mut l.aliased);
    let written = |f: &RustFamily| Family {
        params: f.params.iter().cloned().chain(f.args.iter().flat_map(RustTy::open_lengths)).collect(),
        args: f.args.iter().map(written_type).collect(),
        is: written_type(&f.is),
    };
    let mut lengths = HashMap::new();

    for (name, fns) in &imported.crates.fns {
        if let Some(f) = fns.first() {
            note_lengths(name.clone(), &f.ret, &mut lengths);
        }
    }

    for (name, ty) in &imported.crates.types {
        for (field, t) in &ty.fields {
            note_lengths(format!("{name}.{field}"), t, &mut lengths);
        }
    }

    let families = &imported.crates.families;
    let mut families: HashMap<String, Vec<Family>> =
        families.iter().map(|(name, all)| (name.clone(), all.iter().map(written).collect())).collect();

    // The impls of the program come first, since one of a crate can be for any type.
    for (name, family) in own_families(&items, &imported.crates.traits) {
        families.entry(name).or_default().insert(0, family);
    }

    let file = File {
        items,
        interfaces,
        library,
        other_packages,
        refused,
        unnamed,
        lengths,
        uses_crates: imported.crates.is_used(),
        aliased,
        shapes,
        rust_traits,
        trait_methods,
        rust_signatures,
        families,
        short_comments,
        tests,
        is_eval: shown.is_some(),
        shared_names,
        trait_files,
        unknown_types: l.unknown_types,
        near_names: l.near_names,
    };
    Linked {
        file,
        sources: l.sources,
        errors: l.errors,
        names: l.names,
        crates: imported.crates,
        warnings: l.warnings,
        interface_spans: l.interface_spans,
        mod_targets: l.mod_targets,
        use_targets: l.use_targets,
        module_scopes: l.module_scopes,
        only_built,
        read: imported.read,
        left_out_crates: l.left_out_crates,
        uses_crates: l.uses_crates,
    }
}

/// Puts each constant after those that it uses. They can be in any file.
fn sort_constants(items: &mut [Stmt]) {
    let places: Vec<usize> = (0..items.len()).filter(|i| matches!(items[*i], Stmt::Const { .. })).collect();
    let mut left: Vec<(Stmt, Vec<String>)> = Vec::new();

    for i in &places {
        let constant = std::mem::replace(&mut items[*i], Stmt::Decl { kind: "const", span: 0..0 });
        let mut names = Vec::new();
        refs_stmt(&constant, &mut names, &mut Vec::new());
        left.push((constant, names));
    }

    for place in places {
        let is_left = |name: &String| left.iter().any(|(c, _)| matches!(c, Stmt::Const { name: n, .. } if n == name));
        let next = left.iter().position(|(_, uses)| !uses.iter().any(is_left));

        // One that needs itself is an error, which the checker finds.
        let next = next.or_else(|| {
            let uses = |of: &str| {
                let found = left.iter().find(|(c, _)| matches!(c, Stmt::Const { name, .. } if name == of));
                found.map(|(_, uses)| uses.clone()).unwrap_or_default()
            };
            left.iter().position(|(c, _)| matches!(c, Stmt::Const { name, .. } if way(name, name, &uses).is_some()))
        });
        let next = next.unwrap_or(0);
        items[place] = left.remove(next).0;
    }
}

/// The type whose function makes this value: the `BitVec` of a `BitVec.with_capacity 8`.
fn made_by(value: &mut Expr) -> Option<(&mut String, &Span)> {
    match &mut value.kind {
        ExprKind::Call(f, _) => made_by(f),
        ExprKind::Try { expr, .. } => made_by(expr),
        ExprKind::Field(of, _) => match &mut of.kind {
            ExprKind::Name(name) => Some((name, &of.span)),
            _ => None,
        },
        _ => None,
    }
}

/// See `File::lengths`.
fn note_lengths(name: String, t: &RustTy, lengths: &mut HashMap<String, String>) {
    match t {
        RustTy::Array(_, len) => {
            lengths.insert(name, len.clone());
        }
        RustTy::Tuple(ts) => {
            ts.iter().enumerate().for_each(|(i, t)| note_lengths(format!("{name}.{i}"), t, lengths));
        }
        _ => {}
    }
}

/// What the impls of Rust traits say about the associated types.
fn own_families(items: &[Stmt], traits: &HashMap<String, RustTrait>) -> Vec<(String, Family)> {
    let mut all = Vec::new();

    for item in items {
        let Stmt::Impl(d) = item else { continue };
        let tr = d.trait_name.as_ref().and_then(crate::ast::type_last_name);
        let Some(tr) = tr.filter(|tr| tr.starts_with("Rust.")).and_then(|tr| traits.get(&tr)) else { continue };

        for item in &d.items {
            if let Stmt::Type(TypeItem { name, ty: Some(ty), .. }) = item {
                let is_param = |n: &String| n.len() == 1 || d.bounds.iter().any(|b| b.param == *n);
                let params = crate::check::impl_args(d).filter(is_param).collect();
                let family = Family { params, args: vec![d.ty.clone()], is: ty.clone() };
                all.push((format!("{}.{name}", tr.family), family));
            }
        }
    }

    all
}

/// The types of the program with an `impl Iterator`.
fn iterators(items: &[Stmt], is_std: impl Fn(&Span) -> bool) -> HashMap<String, Span> {
    let last = crate::ast::type_last_name;
    let impls = items.iter().filter_map(|i| if let Stmt::Impl(d) = i { Some(d) } else { None });
    let all = impls.filter(|d| d.trait_name.as_ref().and_then(last).is_some_and(|t| t == "Iterator"));
    all.filter(|d| !is_std(&d.span)).filter_map(|d| Some((last(&d.ty)?, d.span.clone()))).collect()
}

/// The functions that the program's types have: `User.parse`.
fn own_methods(items: &[Stmt]) -> HashSet<String> {
    let mut own = HashSet::new();

    for item in items {
        let Stmt::Impl(d) = item else { continue };
        let Some(of) = crate::ast::type_last_name(&d.ty) else { continue };

        for item in &d.items {
            if let Stmt::Fns { fns, .. } = item {
                own.extend(fns.iter().map(|f| format!("{of}.{}", f.name)));
            }
        }
    }

    own
}

/// `| Json Rust.serde_json.Error from` says what the error comes from, which a crate can ask for.
fn note_causes(items: &[Stmt], traits: &HashMap<String, Vec<Having>>, derives: &mut HashMap<String, Derives>) {
    const DERIVE: &str = "::thiserror::Error";
    let has_derive = |d: &Derives| d.paths.iter().any(|p| p == DERIVE);
    let ours: HashSet<String> = derives.iter().filter(|(_, d)| has_derive(d)).map(|d| d.0.clone()).collect();
    let is_error = |name: &str| {
        let is_of_crate = || match traits.get(&crate::rust_crates::traits_of(name)).map(Vec::as_slice) {
            Some([Having::Type(..), Having::With(all)]) => all.iter().any(|tr| tr == "Error"),
            _ => false,
        };
        name == "Error" || ours.contains(name) || is_of_crate()
    };

    for item in items {
        let Stmt::Enum(e) = item else { continue };
        let Some(derives) = derives.get_mut(&e.name).filter(|d| has_derive(d)) else { continue };
        // Such an error passes on what the other one comes from.
        let is_transparent = |member: &str| {
            let mut all = derives.attributes.get(member).into_iter().flatten();
            all.any(|(text, _)| text.contains("(transparent)"))
        };
        let has_cause = |v: &&VariantDef| match &v.payload {
            VariantPayload::Tuple(types) if v.from && !is_transparent("") && !is_transparent(&v.name) => {
                matches!(&types[..], [Type::Path { segments, args }] if args.is_empty() && is_error(&segments.join(".")))
            }
            _ => false,
        };
        let causes = e.variants.iter().filter(has_cause).map(|v| v.name.clone()).collect();
        derives.causes = causes;
    }
}

/// Rust gets a form of its own of a type with `FromStr` that is in one with a derive which reads
/// such types from a text, as `amount: Money` for `clap`. What is in it needs one then too.
fn read_from_text(items: &[Stmt], derives: &mut HashMap<String, Derives>) {
    let last = crate::ast::type_last_name;
    let mut types = HashMap::new();
    let mut parsed = HashSet::new();

    for item in items {
        let mut parts = Vec::new();

        match item {
            Stmt::Struct(d) if d.generics.is_empty() => {
                d.fields.iter().for_each(|f| names_in_type(&f.1, &mut parts));
                types.insert(d.name.clone(), (parts, d.span.clone()));
            }
            Stmt::Enum(d) if d.generics.is_empty() => {
                for v in &d.variants {
                    match &v.payload {
                        VariantPayload::None => {}
                        VariantPayload::Tuple(ts) => ts.iter().for_each(|t| names_in_type(t, &mut parts)),
                        VariantPayload::Record(fs) => fs.iter().for_each(|f| names_in_type(&f.1, &mut parts)),
                    }
                }

                types.insert(d.name.clone(), (parts, d.span.clone()));
            }
            Stmt::Impl(d) if d.trait_name.as_ref().and_then(last).is_some_and(|tr| tr == FROM_STR) => {
                parsed.extend(last(&d.ty));
            }
            _ => {}
        }
    }

    let reads = |of: &&String| derives.get(*of).is_some_and(|d| d.paths.iter().any(|p| reads_text(p)));
    let found = types.keys().filter(reads).flat_map(|of| &types[of].0).filter(|part| parsed.contains(*part));
    let mut left: Vec<String> = found.cloned().collect();

    while let Some(name) = left.pop() {
        let Some((parts, span)) = types.get(&name).filter(|_| !derives.contains_key(&name)) else { continue };
        let none = Derives {
            paths: Vec::new(),
            attributes: HashMap::new(),
            for_text: (Vec::new(), HashSet::new()),
            causes: HashSet::new(),
            span: span.clone(),
            is_hidden: false,
        };
        derives.insert(name, none);
        left.extend(parts.iter().cloned());
    }
}

/// The type of an `impl` has its parameters in `Option<T>`, and elsewhere that is a `T?`.
fn name_option(t: &mut Type) {
    if let Type::Option(of) = t {
        let args = vec![std::mem::replace(&mut **of, Type::Infer)];
        *t = Type::Path { segments: vec!["Option".into()], args };
    }
}

/// The `Some` in `.Some x` and `Option.Some x`.
fn long_some(e: &Expr) -> Option<&String> {
    let (of, name) = match &e.kind {
        ExprKind::Variant(name) => (None, name),
        ExprKind::Field(of, name) => match &of.kind {
            ExprKind::Name(of) => (Some(of.as_str()), name),
            _ => return None,
        },
        _ => return None,
    };

    let known = match name.as_str() {
        "Some" | "None" => "Option",
        "Ok" | "Err" => "Result",
        _ => return None,
    };

    of.is_none_or(|of| of == known).then_some(name)
}

/// Makes them `Some x`, so that the rest has to know only that one. A `.None` stays if an enum has
/// a `None` of its own, because only the type says which one it is.
fn shorten_some(items: &mut [Stmt]) {
    let enums = items.iter().filter_map(|item| if let Stmt::Enum(e) = item { Some(e) } else { None });
    let own: HashSet<String> = enums.flat_map(|e| &e.variants).map(|v| v.name.clone()).collect();

    each_expr::in_items(items, &mut |e| {
        let is_dotted = matches!(e.kind, ExprKind::Variant(_));
        let Some(name) = long_some(e).filter(|name| !is_dotted || !own.contains(*name)) else { return };
        e.kind = ExprKind::Name(name.clone());
    });
}

/// The types that this one names.
pub(crate) fn names_in_type(t: &Type, names: &mut Vec<String>) {
    match t {
        Type::Path { segments, args } => {
            names.push(segments.join("."));
            args.iter().for_each(|t| names_in_type(t, names));
        }
        Type::Tuple(ts) => ts.iter().for_each(|t| names_in_type(t, names)),
        Type::Option(t) => names_in_type(t, names),
        _ => {}
    }
}

/// The `Copy` structs, and which number all fields of one are, if they are the same.
fn copied_structs(items: &[Stmt]) -> HashMap<String, Option<String>> {
    let is_number = |n: &str| crate::check::INTS.contains(&n) || crate::check::FLOATS.contains(&n);
    let number = |t: &Type| match t {
        Type::Path { segments, .. } => segments.first().filter(|n| is_number(n)).cloned(),
        _ => None,
    };

    let structs = items.iter().filter_map(|item| {
        let Stmt::Struct(s) = item else { return None };
        let is_copied = s.deriving.iter().any(|tr| tr == "Copy");
        let first = s.fields.first().and_then(|(_, t)| number(t));
        let is_same = s.fields.iter().all(|(_, t)| number(t) == first);
        is_copied.then(|| (s.name.clone(), first.filter(|_| is_same)))
    });
    structs.collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Value,
    Struct,
    Type,
}

struct Module {
    /// `Order.Pricing`; empty for the main file.
    name: String,
    /// The number of its package, where 0 is the program's own. The standard
    /// library has none.
    package: Option<usize>,
    /// Where its own `mod` files are.
    dir: PathBuf,
    items: Vec<Stmt>,
    use_lines: Vec<(Vec<UsedName>, Span)>,
    /// What it declares, by short name.
    declared: HashMap<String, Item>,
    /// Which of those are traits.
    traits: HashSet<String>,
    mods: HashMap<String, usize>,
    /// Its `.nz` file, in the joined text.
    range: Span,
    interface: Option<Listing>,
    /// By short name.
    tests: Vec<Test>,
    /// An `extern` block, which only the file around it sees.
    is_c: bool,
}

fn has_rust_derive(deriving: &[String]) -> bool {
    deriving.iter().any(|name| name.starts_with("Rust."))
}

/// What a `.nzi` file lists, by short name.
#[derive(Default)]
struct Listing {
    file: String,
    range: Span,
    names: HashSet<String>,
    types: HashMap<String, Listed>,
    /// `package val`: those of `names` that other packages don't see.
    in_package: HashSet<String>,
    /// The `use` lines: in `lib.nzi`, what other packages see of its modules.
    shown: HashMap<String, (Vec<String>, Span)>,
}

/// What the name of a type gets in front of it, if the main file declares it
/// and the language has one of that name too, or it is one letter: `struct List`
/// is `Main.List`.
pub(crate) const OWN: &str = "Main.";

impl Module {
    fn std(&self) -> bool {
        self.package.is_none()
    }
    /// The text of its files.
    fn ranges(&self) -> impl Iterator<Item = Span> {
        [Some(self.range.clone()), self.interface.as_ref().map(|i| i.range.clone())].into_iter().flatten()
    }
    fn full(&self, name: &str) -> String {
        // The library's `Set` is the type in its module `Set`.
        let is_the_type = self.std() && short_name(&self.name) == name;

        if self.name.is_empty() {
            let is_type = matches!(self.declared.get(name), Some(Item::Struct | Item::Type));

            // The library still calls the language's `drop` when the main
            // file declares its own. A letter alone is a type parameter.
            if is_built_in(name) || is_type && (is_taken(name) || name.len() == 1) {
                format!("{OWN}{name}")
            } else {
                name.to_string()
            }
        } else if is_the_type {
            self.name.clone()
        } else {
            format!("{}.{name}", self.name)
        }
    }
}

fn traits(items: &[Stmt]) -> HashSet<String> {
    items.iter().filter_map(|item| if let Stmt::Trait(t) = item { Some(t.name.clone()) } else { None }).collect()
}

/// What these items are called, and what they are.
fn declared(items: &[Stmt]) -> HashMap<String, Item> {
    let mut declared = HashMap::new();

    for item in items {
        match item {
            Stmt::Fns { fns, .. } => declared.extend(fns.iter().map(|f| (f.name.clone(), Item::Value))),
            Stmt::Const { name, .. } => drop(declared.insert(name.clone(), Item::Value)),
            Stmt::Struct(s) => drop(declared.insert(s.name.clone(), Item::Struct)),
            Stmt::Enum(e) => drop(declared.insert(e.name.clone(), Item::Type)),
            Stmt::Trait(t) => drop(declared.insert(t.name.clone(), Item::Type)),
            Stmt::Type(t) => drop(declared.insert(t.name.clone(), Item::Type)),
            _ => {}
        }
    }

    declared
}

/// Types of Rust's own library that functions of crates take and give.
const RUST_TYPES: &[&str] = &[
    "cell.Cell",
    "cell.RefCell",
    "collections.BinaryHeap",
    "collections.VecDeque",
    "rc.Rc",
    "sync.Arc",
    "sync.Mutex",
    "sync.RwLock",
];

/// What a name or a path means.
#[derive(Clone, PartialEq)]
enum Target {
    Item(String, Item),
    Module(usize),
    /// `crossterm.event`, a module of a Rust crate.
    RustModule(Vec<String>),
}

/// `use Crate.Order.*`
struct Star {
    /// `Crate.Order`
    path: String,
    from: Place,
    span: Span,
    is_used: bool,
}

/// What has names in it.
#[derive(Clone)]
enum Place {
    Module(usize),
    /// `Nozomi`, with a name for each module.
    Library,
    Rust(RustModule),
}

#[derive(Default)]
struct Linker {
    /// Where the program uses a crate or a package that it doesn't list, by the message about that.
    unlisted: HashMap<String, HashSet<usize>>,
    sources: Sources,
    modules: Vec<Module>,
    /// The first module of each name, without those of the library.
    own_modules: HashMap<String, usize>,
    errors: Vec<CheckError>,
    loaded_std: HashMap<&'static str, usize>,
    /// Which modules of the library each module uses.
    uses_std: HashSet<(usize, usize)>,
    edited: Vec<(String, String)>,
    crates_for: CratesFor,
    loaded_methods: HashSet<&'static str>,
    names: Names,
    interface_spans: HashMap<Span, Span>,
    mod_targets: Vec<(Span, Span)>,
    use_targets: Vec<(Span, UseTarget)>,
    module_scopes: Vec<ModuleScope>,
    /// The traits after a `dyn`, and where one of those is.
    dyns: Vec<(String, Span)>,
    /// Is there a `.Some x` or an `Option.Some x`?
    has_long_some: bool,
    /// The name being read is the trait of an `impl`.
    is_impl: bool,
    /// `type Row = Vector<u32>`, by the full name.
    aliases: HashMap<String, type_names::Alias>,
    /// See `File`.
    aliased: HashMap<Span, Aliased>,
    /// Those whose meaning is being looked up.
    inside_aliases: Vec<String>,
    /// The text of the methods that `distinct` types get.
    written_for_types: Vec<Span>,
    /// Every `x.name` in the program, and every operator.
    members: HashSet<String>,
    /// The file the program starts at.
    program: String,
    with_examples: bool,
    rust: Option<Importer>,
    /// About its crates, from the round before.
    read: AlreadyRead,
    /// Only what needs no crate is looked at.
    without_crates: bool,
    /// And something would have needed one, or Rust's library.
    left_out_crates: bool,
    uses_crates: bool,
    /// An `async` function that an interface lists, in a program whose main file has one.
    gives_futures: Option<Span>,
    /// What a module uses of them, or `*`.
    left_out: HashSet<(usize, String)>,
    /// Those of `package.toml`, once something may need them.
    packages: Option<Packages>,
    has_package_error: bool,
    /// The module of each package that is read already.
    roots: HashMap<usize, usize>,
    derives: HashMap<String, Derives>,
    c_libraries: Vec<CLibrary>,
    /// The type parameters of the function being resolved, and of what is around it.
    type_params: Vec<String>,
    /// Where the examples in docs start.
    examples: HashSet<usize>,
    // The module being resolved:
    at: usize,
    is_in_example: bool,
    /// The path being looked up starts with the package's own name, as its users write it.
    as_user: bool,
    /// The name of the package itself, in code. Only an example asks for it.
    own_name: Option<String>,
    uses: HashMap<String, Target>,
    /// Those that nothing has used yet, where they are, and what to remove.
    unused: HashMap<String, Vec<(Span, Span)>>,
    stars: Vec<Star>,
    warnings: Vec<CheckError>,
    locals: Vec<HashSet<String>>,
    /// The type whose name is being looked up, for the errors about it.
    in_type: Option<String>,
    /// See `File`.
    unknown_types: HashMap<String, UnknownType>,
    near_names: HashMap<String, String>,
}

impl Linker {
    fn error(&mut self, code: &'static str, span: &Span, message: String, help: Option<String>) {
        if !self.errors.iter().any(|e| e.span == *span && e.of_type == self.in_type) {
            let of_type = self.in_type.clone();
            self.errors.push(CheckError { help, of_type, ..CheckError::new(code, span, message) });
        }
    }

    /// Read a file, and its interface if it has one: a path and a text.
    fn add(
        &mut self,
        name: &str,
        path: String,
        text: &str,
        dir: PathBuf,
        package: Option<usize>,
        interface: Option<(String, String)>,
    ) -> usize {
        let start = self.sources.add(path, text);
        let range = start..start + text.len();
        let mut items = self.parse(range.clone());
        let blocks: Vec<Stmt> = items.extract_if(.., |i| matches!(i, Stmt::Extern(_))).collect();
        self.left_out(range.clone());
        let mut tests = self.tests(&items);
        let interface = interface.map(|(nzi, text)| {
            let start = self.sources.add(nzi.clone(), &text);
            let range = start..start + text.len();
            let listed = self.parse(range.clone());
            self.left_out(range.clone());
            Listing { range, ..self.apply_interface(&nzi, listed, &mut items) }
        });

        if self.with_examples && package == Some(0) {
            for part in [Some(range.clone()), interface.as_ref().map(|i| i.range.clone())].into_iter().flatten() {
                self.examples(part, &mut items, &mut tests);
            }
        }

        self.add_impls(&mut items);
        let use_line =
            |i: &Stmt| if let Stmt::Use { names, span } = i { Some((names.clone(), span.clone())) } else { None };
        self.modules.push(Module {
            use_lines: items.iter().filter_map(use_line).collect(),
            name: name.to_string(),
            package,
            dir,
            declared: declared(&items),
            traits: traits(&items),
            items,
            mods: HashMap::new(),
            range,
            interface,
            tests: if package == Some(0) { tests } else { Vec::new() },
            is_c: false,
        });
        let at = self.modules.len() - 1;
        self.add_aliases(at);

        for block in blocks {
            if let Stmt::Extern(block) = block {
                self.c_library(at, block);
            }
        }

        if package.is_some() && !name.is_empty() {
            self.own_modules.entry(short_name(name).to_string()).or_insert(at);
        }

        at
    }

    /// `extern "sqlite3" as Sqlite` in the file of module `around`: a module with what the block
    /// lists.
    fn c_library(&mut self, around: usize, block: ExternDef) {
        let ExternDef { library, name, items, span } = block;
        let module = &self.modules[around];

        if module.declared.contains_key(&name) || module.mods.contains_key(&name) {
            return self.error("duplicate-name", &span, format!("`{name}` is declared twice in this file"), None);
        }

        let package = module.package;
        let packages = if CLibrary::is_always(&library) { None } else { Some(self.packages()) };
        let package_of = packages.zip(package).and_then(|(all, p)| all.all.get(p));
        let from = package_of.map(|p| (p.folder.as_path(), p.manifest.as_str()));

        match CLibrary::find(&library, &span, from) {
            Ok(library) => self.c_libraries.push(library),
            Err((message, help)) => self.error("c-library", &span, message, help),
        }

        let mut names = HashSet::new();
        let mut functions = Vec::new();
        let mut last = span.end;

        for item in items {
            last = last.max(stmt_span(&item).end);

            let (of, at) = match &item {
                Stmt::Val(v) => (&v.name, &v.span),
                Stmt::Struct(s) => (&s.name, &s.span),
                _ => (&String::new(), &(0..0)),
            };

            if !of.is_empty() && !names.insert(of.clone()) {
                self.error("duplicate-name", at, format!("`{of}` is declared twice in this block"), None);
                continue;
            }

            functions.extend(self.c_item(item));
        }

        self.modules.push(Module {
            name: self.modules[around].full(&name),
            package,
            dir: PathBuf::new(),
            declared: declared(&functions),
            traits: HashSet::new(),
            items: functions,
            use_lines: Vec::new(),
            mods: HashMap::new(),
            range: span.start..last,
            interface: None,
            tests: Vec::new(),
            is_c: true,
        });
        let m = self.modules.len() - 1;
        self.modules[around].mods.insert(name, m);
    }

    fn c_item(&mut self, item: Stmt) -> Option<Stmt> {
        let (at, message, help) = match item {
            Stmt::Val(v) if v.receiver.is_some() => {
                (v.span, "a C function has no `self`", "give what it takes a type of its own, such as `*mut sqlite3`")
            }
            Stmt::Val(v) if !v.bounds.is_empty() => {
                (v.span, "a C function has no type parameters", "write a line for each type that it takes")
            }
            Stmt::Val(v) if v.is_unsafe => {
                (v.span, "every C function is `unsafe`", "leave the word out: a call needs `unsafe` anyway")
            }
            Stmt::Val(v) => {
                let is_ignorable = v.is_ignorable;
                let def = FnDef { is_unsafe: true, is_c: true, is_ignorable, ..dyn_traits::stub(&v) };
                return Some(Stmt::Fns { rec: false, fns: vec![def] });
            }
            // `LibC.tm { … }` would be a call of `tm`.
            Stmt::Struct(s) if !s.fields.is_empty() && !s.name.starts_with(|c: char| c.is_uppercase()) => {
                let help = "choose any name: C only sees the order and the types of the fields";
                (s.span, "a struct with fields starts with a capital letter", help)
            }
            Stmt::Struct(s) if s.generics.is_empty() => {
                return Some(Stmt::Struct(StructDef { is_c: true, ..s }));
            }
            Stmt::Struct(s) => (s.span, "a C struct has no type parameters", "write a struct for each type"),
            Stmt::Decl { kind: "val", span } => {
                self.unread_val(&span);
                return None;
            }
            Stmt::Decl { kind: "attribute", span } => {
                self.attribute(&span, false);
                return None;
            }
            other => (stmt_span(&other), "an `extern` block lists functions and structs", "put this below the block"),
        };
        self.error("c-library", &at, message.into(), Some(help.into()));
        None
    }

    fn parse(&mut self, part: Span) -> Vec<Stmt> {
        let text = &self.sources.text[..part.end];
        let (file, errors) = step("parse", || nozomi_syntax::parser::parse_part(text, part.start));
        self.syntax_errors(errors);
        type_names::wrappers_as_structs(file.items)
    }

    fn syntax_errors(&mut self, errors: Vec<nozomi_syntax::tree::ParseError>) {
        self.errors.extend(errors.into_iter().map(syntax_error));
    }

    /// Make a test of each example in this file.
    fn examples(&mut self, file: Span, items: &mut Vec<Stmt>, tests: &mut Vec<Test>) {
        let text = self.sources.text[file.clone()].to_string();

        for example in examples::find(&text) {
            let whole = self.sources.text[..file.start].to_string() + &examples::alone(&text, &example.span);
            let (body, errors) = nozomi_syntax::parser::parse_indented(&whole, file.start);
            self.syntax_errors(errors);
            let Some(body) = body else { continue };
            let is_taken = |name: &String| {
                items.iter().any(|i| matches!(i, Stmt::Fns { fns, .. } if fns.iter().any(|f| f.name == *name)))
            };
            let names = (1..).map(|n| match n {
                1 => format!("example_{}", example.about),
                _ => format!("example_{}_{n}", example.about),
            });
            let name = names.into_iter().find(|name| !is_taken(name)).expect("there is always another number");
            let is_async = lex(&whole[file.start + example.span.start..]).tokens.iter().any(|t| {
                let at = file.start + example.span.start;
                whole[at + t.range.start..at + t.range.end] == *"await"
            });
            tests.push(Test { name: name.clone(), span: body.span.clone() });
            self.examples.insert(body.span.start);
            items.push(Stmt::Fns { rec: false, fns: vec![FnDef { is_async, ..function(&name, body) }] });
        }
    }

    /// The functions with `#[test]` above them.
    fn tests(&mut self, items: &[Stmt]) -> Vec<Test> {
        let mut tests = Vec::new();

        for (i, item) in items.iter().enumerate() {
            let Stmt::Decl { kind: "attribute", span } = item else { continue };
            self.attribute(span, true);

            if self.sources.text(span).trim() != TEST {
                continue;
            }

            let is_attribute = |s: &&Stmt| matches!(s, Stmt::Decl { kind: "attribute", .. });

            match items[i + 1..].iter().find(|s| !is_attribute(s)) {
                Some(Stmt::Fns { fns, .. }) if fns[0].params.is_empty() => {
                    tests.push(Test { name: fns[0].name.clone(), span: fns[0].span.clone() });
                }
                other => {
                    let at = match other {
                        Some(Stmt::Fns { fns, .. }) => fns[0].span.clone(),
                        _ => span.clone(),
                    };

                    let help = "write `let adds_tax () = …` under it".to_string();
                    self.error("wrong-test", &at, "a test is a function without arguments".into(), Some(help));
                }
            }
        }

        tests
    }

    /// Is this one that means something here?
    fn attribute(&mut self, span: &Span, is_outside: bool) {
        let text = self.sources.text(span).trim().to_string();
        let name = text.trim_start_matches("#[").split(['(', ']']).next().unwrap_or_default().trim().to_string();

        match name.as_str() {
            "expect" => {}
            "test" if text != TEST => {
                self.error("wrong-test", span, format!("`{TEST}` takes nothing"), None);
            }
            "test" if is_outside => {}
            "test" => {
                let help = "put the test in the `.nz` file, outside of everything else".to_string();
                self.error("wrong-test", span, "nothing runs a test that is inside something".into(), Some(help));
            }
            "derive" => {
                let help = "write `struct Order deriving Eq`, as `nozomi fmt` does".to_string();
                let fix = self.as_deriving(span);
                self.error("syntax", span, "Nozomi has no `#[derive]`".into(), Some(help));

                if let Some(e) = self.errors.last_mut() {
                    e.fix = fix;
                }
            }
            "cfg" if text.contains("test") => {
                let help = "leave it out: tests stand beside the code, and only `nozomi test` runs them".to_string();
                self.error("unknown-name", span, "there is no attribute `cfg`".into(), Some(help));
            }
            _ => {
                let help = "there are two: `#[test]` and `#[expect(…)]`".to_string();
                self.error("unknown-name", span, format!("there is no attribute `{name}`"), Some(help));
            }
        }
    }

    /// Where an attribute names a function or a constant of this file, and for what: the `make` of
    /// `#[serde(default = "make")]`.
    fn own_value_in<'t>(&self, attribute: &'t str) -> Option<(&'t str, Span)> {
        const TAKE_TEXTS: &[&str] = &["default", "serialize_with", "deserialize_with", "skip_serializing_if"];
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let is_outside = |at: usize| attribute[..at].matches('"').count() % 2 == 0;

        attribute.match_indices('=').filter(|(at, _)| is_outside(*at)).find_map(|(at, _)| {
            let key = attribute[..at].trim_end().rsplit(|c| !is_word(c)).next()?;
            let after = attribute[at + 1..].trim_start();
            let in_text = after.strip_prefix('"');
            let value = in_text.unwrap_or(after);
            let name = value.split(|c| !is_word(c)).next()?;
            let rest = &value[name.len()..];

            let is_named = match in_text {
                Some(_) => TAKE_TEXTS.contains(&key) && rest.starts_with('"'),
                None => !rest.starts_with("::"),
            };
            let is_own = self.modules[self.at].declared.get(name) == Some(&Item::Value);
            let start = attribute.len() - value.len();
            (is_named && is_own).then_some((key, start..start + name.len()))
        })
    }

    /// `struct Dog deriving Debug, Clone` for the `#[derive(Debug, Clone)]` above it
    fn as_deriving(&self, span: &Span) -> Option<Fix> {
        let text = self.sources.text(span).trim();
        let names = text.strip_prefix("#[derive(")?.strip_suffix(")]")?;
        let mut known = Vec::new();

        for name in names.split(',').map(str::trim).filter(|name| !name.is_empty()) {
            let own = match name {
                "PartialEq" => "Eq",
                "PartialOrd" => "Ord",
                "Eq" | "Ord" | "Hash" | "Copy" | "Clone" | "Debug" | "Default" => name,
                _ => return None,
            };

            if !known.contains(&own) {
                known.push(own);
            }
        }

        let after = &self.sources.text[span.end..];
        let head = after.trim_start();
        let is_type = head.starts_with("struct ") || head.starts_with("enum ");
        let line = head.lines().next()?;
        let is_name = |c: char| c.is_alphanumeric() || "_ <>,".contains(c);
        let end = line.find(|c| !is_name(c)).unwrap_or(line.len());

        if !is_type || line.contains(" deriving ") || known.is_empty() {
            return None;
        }

        let start = span.end + after.len() - head.len();
        let end = start + line[..end].trim_end().len();
        let edit = |span: Span, new: String| crate::fix::Edit { span, new, from: None, after: None };
        let edits =
            vec![edit(span.start..start, String::new()), edit(end..end, format!(" deriving {}", known.join(", ")))];
        Some(Fix { applies: Applies::Machine, edits })
    }

    /// What the parser reads and leaves out: `'a`, which nothing in a program
    /// needs.
    fn left_out(&mut self, part: Span) {
        let text = &self.sources.text[part.clone()];

        if !text.contains('\'') {
            return;
        }

        for t in lex(text).tokens {
            let span = part.start + t.range.start..part.start + t.range.end;

            if t.kind == TokenKind::Lifetime {
                let message = format!("leave out `{}`: Nozomi has no lifetimes", self.sources.text(&span));
                let help = "the compiler finds out what a borrow points into".to_string();
                self.error("syntax", &span, message, Some(help));
            }
        }
    }

    /// Check what `order.nzi` lists against the items of `order.nz`, and give
    /// those the types it writes.
    fn apply_interface(&mut self, file: &str, listed: Vec<Stmt>, items: &mut Vec<Stmt>) -> Listing {
        let file = Path::new(file).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let source = file.trim_end_matches('i').to_string();
        let mut out = Listing { file: file.clone(), ..Listing::default() };
        let missing = |l: &mut Self, span: &Span, what: String| {
            let help = "take the line out, or write the name that it has there now".to_string();
            let message = format!("`{file}` lists {what}, but `{source}` doesn't have it");
            l.error("interface-mismatch", span, message, Some(help));
        };
        // The types come first: an `impl` may stand above its type.
        let mut moved = Vec::new();
        let mut rest = Vec::new();

        for item in listed {
            match item {
                Stmt::Struct(s) if s.fields.is_empty() => {
                    let Some(own) = items.iter().find_map(|i| {
                        if let Stmt::Struct(d) = i {
                            (d.name == s.name).then_some(d)
                        } else {
                            None
                        }
                    }) else {
                        missing(self, &s.span, format!("the struct `{}`", s.name));
                        continue;
                    };

                    if let Some(d) = s.deriving.iter().find(|d| !own.deriving.contains(d)) {
                        self.error(
                            "interface-mismatch",
                            &s.span,
                            format!("`{file}` says `{}` derives `{d}`, but `{source}` doesn't", s.name),
                            None,
                        );
                    }

                    out.names.insert(s.name.clone());
                    let has_rust_derive = has_rust_derive(&s.deriving);
                    out.types.insert(s.name, Listed { has_rust_derive, ..Listed::default() });
                    self.interface_spans.insert(own.span.clone(), s.span.clone());
                }
                Stmt::Struct(StructDef { ref name, ref deriving, ref span, .. })
                | Stmt::Enum(EnumDef { ref name, ref deriving, ref span, .. }) => {
                    let has_rust_derive = has_rust_derive(deriving);
                    let twice = items.iter().find_map(|i| match i {
                        Stmt::Struct(d) => (d.name == *name).then_some(&d.deriving),
                        Stmt::Enum(d) => (d.name == *name).then_some(&d.deriving),
                        _ => None,
                    });

                    if let Some(own) = twice {
                        let lost: Vec<&str> =
                            own.iter().filter(|d| !deriving.contains(d)).map(String::as_str).collect();
                        let and = match lost.is_empty() {
                            true => String::new(),
                            false => format!(", and write its `deriving {}` in `{file}`", lost.join(", ")),
                        };
                        self.error(
                            "duplicate-name",
                            span,
                            format!("`{name}` is written in `{file}` and in `{source}`"),
                            Some(format!(
                                "a type the interface shows is written only there: remove it from `{source}`{and}"
                            )),
                        );
                    }

                    out.names.insert(name.clone());
                    let from = matches!(&item, Stmt::Struct(s) if s.is_distinct).then(|| "from".to_string());
                    out.types.insert(
                        name.clone(),
                        Listed {
                            fields: true,
                            methods: from.into_iter().collect(),
                            has_rust_derive,
                            ..Listed::default()
                        },
                    );
                    moved.push(item);
                }
                Stmt::Trait(mut t) => {
                    out.names.insert(t.name.clone());
                    let own = items.iter().position(|i| matches!(i, Stmt::Trait(own) if own.name == t.name));

                    if let Some(Stmt::Trait(own)) = own.map(|i| items.remove(i)) {
                        self.add_bodies(&file, &mut t, own);
                    }

                    moved.push(Stmt::Trait(t));
                }
                Stmt::Type(TypeItem { ref name, ref span, .. }) => {
                    if items.iter().any(|i| matches!(i, Stmt::Type(own) if own.name == *name)) {
                        let message = format!("`{name}` is written in `{file}` and in `{source}`");
                        let help =
                            format!("a type the interface shows is written only there: remove it from `{source}`");
                        self.error("duplicate-name", span, message, Some(help));
                    }

                    out.names.insert(name.clone());
                    moved.push(item);
                }
                Stmt::Use { ref names, .. } => {
                    for UsedName { path, span } in names {
                        let name = path.last().cloned().unwrap_or_default();

                        if name == EVERYTHING {
                            let help = "list them, as in `use Crate.Order.{Order, ship}`".to_string();
                            let message = format!("`{file}` has to say which names it takes");
                            self.error("syntax", span, message, Some(help));
                        }

                        out.shown.insert(name, (path.clone(), span.clone()));
                    }

                    moved.push(item);
                }
                other => rest.push(other),
            }
        }

        let mut used = UsedNames::new();

        for item in moved.iter().chain(&*items) {
            let Stmt::Use { names, .. } = item else { continue };
            used.extend(names.iter().filter_map(|n| Some((n.path.last()?.clone(), n.path.join(".")))));
        }

        for item in rest {
            match item {
                Stmt::Val(v) => {
                    out.names.insert(v.name.clone());

                    if v.in_package {
                        out.in_package.insert(v.name.clone());
                    }

                    let constant = items.iter_mut().find_map(|i| {
                        if let Stmt::Const { name, ty, span, .. } = i {
                            (*name == v.name).then_some((ty, span.clone()))
                        } else {
                            None
                        }
                    });

                    if let Some((ty, const_span)) = constant {
                        let is_same =
                            ty.as_ref().is_none_or(|own| meant(own, "Self", &used) == meant(&v.ret, "Self", &used));

                        if !is_same || !v.params.is_empty() {
                            let says = self.sources.text[v.span.clone()].trim().to_string();
                            let message = format!("`{}` doesn't match its interface", v.name);
                            self.error(
                                "interface-mismatch",
                                &const_span,
                                message,
                                Some(format!("`{file}` says `{says}`")),
                            );
                            continue;
                        }

                        ty.get_or_insert(v.ret);
                        self.interface_spans.insert(const_span, v.span.clone());
                        continue;
                    }

                    let def = items.iter_mut().find_map(|i| {
                        if let Stmt::Fns { fns, .. } = i {
                            fns.iter_mut().find(|f| f.name == v.name)
                        } else {
                            None
                        }
                    });

                    match def {
                        Some(def) => {
                            self.interface_spans.insert(def.span.clone(), v.span.clone());
                            self.apply_val(&file, v, def, "Self", &used);
                        }
                        None => missing(self, &v.span, format!("`{}`", v.name)),
                    }
                }
                Stmt::Impl(imp) => {
                    let name = |t: &Type| crate::ast::type_last_name(t).unwrap_or_default();
                    let (of, tr) = (name(&imp.ty), imp.trait_name.as_ref().map(name));
                    let own = |i: &ImplDef| name(&i.ty) == of && i.trait_name.as_ref().map(name) == tr;

                    if let Some(tr) = &tr {
                        if !items.iter().any(|i| matches!(i, Stmt::Impl(i) if own(i))) {
                            missing(self, &imp.span, format!("`impl {tr} for {of}`"));
                        }
                    }

                    for item in imp.items {
                        if let Stmt::Type(t) = &item {
                            let impls = items.iter().filter_map(|i| if let Stmt::Impl(i) = i { Some(i) } else { None });
                            let mut types = impls.filter(|i| own(i)).flat_map(|i| &i.items).filter_map(|i| match i {
                                Stmt::Type(own) if own.name == t.name => Some(own),
                                _ => None,
                            });

                            match types.next() {
                                Some(own) => self.same_type(&file, t, own, &used),
                                None => missing(self, &t.span, format!("`type {}` of `{of}`", t.name)),
                            }

                            continue;
                        }

                        let Stmt::Val(v) = item else {
                            self.not_in_interface(&item, &source);
                            continue;
                        };

                        if tr.is_none() {
                            let listed = out.types.entry(of.clone()).or_default();
                            listed.methods.insert(v.name.clone());

                            if v.in_package {
                                listed.in_package.insert(v.name.clone());
                            }
                        }

                        let mut methods = items
                            .iter_mut()
                            .filter_map(|i| if let Stmt::Impl(i) = i { own(i).then_some(&mut i.items) } else { None })
                            .flatten();
                        let def = methods.find_map(|i| {
                            if let Stmt::Fns { fns, .. } = i {
                                fns.iter_mut().find(|f| f.name == v.name)
                            } else {
                                None
                            }
                        });

                        match def {
                            Some(def) => {
                                self.interface_spans.insert(def.span.clone(), v.span.clone());
                                self.apply_val(&file, v, def, &of, &used);
                            }
                            None => missing(self, &v.span, format!("the method `{}` of `{of}`", v.name)),
                        }
                    }
                }
                Stmt::Mod { name, span } => {
                    if !items.iter().any(|i| matches!(i, Stmt::Mod { name: n, .. } if *n == name)) {
                        missing(self, &span, format!("`mod {name}`"));
                    }

                    out.names.insert(name);
                }
                other => self.not_in_interface(&other, &source),
            }
        }

        // Methods of a type that isn't listed don't make it public.
        moved.append(items);
        *items = moved;
        out
    }

    /// A `val` line that the parser skipped.
    fn unread_val(&mut self, span: &Span) {
        let text = self.sources.text(span).trim_end().to_string();
        let message = "this `val` line can't be read".to_string();
        let ty = text.strip_prefix("val async ").and_then(|rest| Some((rest, rest.split_once(" : ")?.1)));

        // `val async twice : u32 -> u32`, where the `async` goes with the result.
        let Some((rest, ty)) = ty else {
            let help = "it looks like `val name : &self -> u32 -> ~label:bool -> String`".to_string();
            return self.error("syntax", span, message, Some(help));
        };

        let ret = ty.rsplit_once("-> ").map_or(ty, |(_, ret)| ret);
        let right = format!("val {}async {ret}", &rest[..rest.len() - ret.len()]);
        let is_plain = !text.contains(['\n', '(']);
        let help = if is_plain { format!("write `{right}`") } else { "the `async` comes before the result".into() };
        let before = self.errors.len();
        self.error("syntax", span, message, Some(help));

        if let Some(e) = self.errors.get_mut(before).filter(|_| is_plain) {
            e.fix = Fix::replace(Applies::Machine, span.start..span.start + text.len(), right);
        }
    }

    fn not_in_interface(&mut self, item: &Stmt, source: &str) {
        match item {
            Stmt::Decl { kind: "val", span } => self.unread_val(span),
            Stmt::Decl { kind: "attribute", span } => self.attribute(span, false),
            Stmt::Decl { span, kind } => {
                self.error("unsupported", span, format!("`{kind}` isn't supported in an interface yet"), None)
            }
            other => self.error(
                "syntax",
                &stmt_span(other),
                "an interface lists types and `val` lines".into(),
                Some(format!("the code goes in `{source}`")),
            ),
        }
    }

    /// The interface has a trait's `val` lines, and the source the bodies of
    /// its default methods.
    fn add_bodies(&mut self, file: &str, listed: &mut TraitDef, own: TraitDef) {
        for item in own.items {
            if let Stmt::Fns { .. } = item {
                listed.items.push(item);
                continue;
            }

            let message = format!("the lines of the trait `{}` are written in `{file}`", own.name);
            let help = "keep only the bodies of its default methods here".to_string();
            self.error("interface-mismatch", &stmt_span(&item), message, Some(help));
        }
    }

    /// `type Item = u32` in the interface and in the `impl`.
    fn same_type(&mut self, file: &str, listed: &TypeItem, own: &TypeItem, used: &UsedNames) {
        // The length in `[u32; 3]` has a place, so the types themselves differ.
        let whole = |t: &TypeItem| t.ty.as_ref().map(|t| meant(t, "Self", used));

        if whole(listed) != whole(own) {
            let says = self.sources.text[listed.span.clone()].trim().to_string();
            let message = format!("`{}` doesn't match its interface", own.name);
            self.error("interface-mismatch", &own.span, message, Some(format!("`{file}` says `{says}`")));
        }
    }

    /// A trait can't say `&mut self { log }`.
    fn no_fields_of_self(&mut self, items: &[Stmt]) {
        for item in items {
            if let Stmt::Val(ValDef { is_ignorable: true, span, .. }) = item {
                let help = "write it before the `val` of the function itself, in an interface".to_string();
                self.error("unsupported", span, "a trait has no `ignorable` lines".into(), Some(help));
            }

            let Stmt::Val(ValDef { listed_self: Some(own), .. }) = item else { continue };

            if own.fields.is_some() {
                let help = "leave the fields out: the method can use all of `self`".to_string();
                let message = "a trait doesn't know which fields a type has".to_string();
                self.error("unsupported", &own.span, message, Some(help));
            }
        }
    }

    /// Give `def` the types of its `val` line, and compare what both write.
    /// `of` is what `Self` stands for.
    fn apply_val(&mut self, file: &str, v: ValDef, def: &mut FnDef, of: &str, used: &UsedNames) {
        let is_hole =
            |t: &Type| crate::print::ty(t).split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w == "_");
        if v.params.iter().map(|p| &p.ty).chain([&v.ret]).any(is_hole) {
            let help = "an interface says every type: put it where the `_` is".to_string();
            self.error(
                "annotation-needed",
                &v.span,
                format!("`{}` has a type that isn't written yet", v.name),
                Some(help),
            );
            return;
        }

        let unit = matches!(&v.params[..], [ValParam { label: None, ty: Type::Tuple(t), .. }] if t.is_empty());
        let params = if unit { Vec::new() } else { v.params };

        // An ordinary function can also give a future.
        let (ret, is_async) = match v.ret {
            Type::Path { segments, mut args } if def.is_async && segments == [ASYNC] => (args.remove(0), true),
            ret => (ret, false),
        };

        if is_async && self.modules.first().is_none_or(|main| main.interface.is_some()) {
            self.gives_futures.get_or_insert(v.span.clone());
        }

        let same = v.receiver == def.receiver
            && v.is_unsafe == def.is_unsafe
            && is_async == def.is_async
            && unit == (def.unit_param && def.params.is_empty())
            && params.iter().map(|p| &p.label).eq(def.params.iter().map(|p| &p.label));
        let differs = |a: &Type, b: &Option<Type>| b.as_ref().is_some_and(|b| meant(a, of, used) != meant(b, of, used));

        if !same || differs(&ret, &def.ret) || params.iter().zip(&def.params).any(|(p, d)| differs(&p.ty, &d.ty)) {
            let line = self.sources.text[v.span.clone()].trim().to_string();
            let name = def.span.clone();
            let right = own_val(def, &params, &ret).filter(|right| {
                let is_plain = v.bounds.is_empty() && v.listed_self.is_none() && !v.is_ignorable && !v.default;
                is_plain && *right != line
            });
            let help = match right {
                Some(right) if v.in_package => format!("`{file}` says `{line}`: for this one, write `package {right}`"),
                Some(right) => format!("`{file}` says `{line}`: for this one, write `{right}`"),
                None => format!("`{file}` says `{line}`"),
            };
            let message = format!("`{}` doesn't match its interface", def.name);
            self.error("interface-mismatch", &name, message, Some(help));
            return;
        }

        let is_result = |t: &Type| matches!(t, Type::Path { segments, .. } if segments == &["Result"]);

        if v.is_ignorable && (is_async || is_result(&ret)) {
            let (what, help) = match is_async {
                true => ("future", "without `await`, the function doesn't run"),
                false => ("`Result`", "it says what went wrong, which a call should always look at"),
            };
            self.error("unsupported", &v.span, format!("a {what} is never `ignorable`"), Some(help.into()));
        }

        for (p, d) in params.into_iter().zip(&mut def.params) {
            d.ty = Some(p.ty);

            if d.default.is_none() {
                d.default = p.default;
            }
        }

        def.ret = Some(ret);
        def.listed_self = v.listed_self;
        def.is_ignorable = v.is_ignorable;

        // One that the `val` has twice stays, for the error about it.
        let own = def.generics.clone();

        for b in v.bounds.into_iter().filter(|b| !own.contains(&b.param)) {
            def.generics.push(b.param.clone());
            def.bounds.push(b);
        }
    }

    /// Can the module being resolved use `name` from module `m`?
    fn is_visible(&self, m: usize, name: &str) -> bool {
        let is_listed = |l: &Listing| l.names.contains(name) && !(self.is_outside(m) && l.in_package.contains(name));
        (!self.as_user && self.within(self.at, m))
            || self.modules[m].interface.as_ref().map_or(!self.is_outside(m), is_listed)
    }

    /// An error if it can't.
    fn visible(&mut self, m: usize, name: &str, span: &Span) {
        if self.is_visible(m, name) {
            return;
        }

        let module = &self.modules[m];
        let short = self.name_of(m);

        let (message, help) = match &module.interface {
            Some(l) if l.names.contains(name) => {
                (format!("`{name}` is private to its package"), format!("`{}` lists it with `package val`", l.file))
            }
            Some(l) => (
                format!("`{name}` is private to the {} `{short}`", if self.is_root(m) { "package" } else { "module" }),
                format!("list it in `{}` to make it public", l.file),
            ),
            None => (
                format!("`{name}` is private to its package"),
                format!("other packages see what `{}.nzi` lists, and there is none", snake(short)),
            ),
        };

        self.error("private", span, message, Some(help));
    }
    /// Is module `a` module `m`, or inside it?
    fn within(&self, a: usize, m: usize) -> bool {
        let (a, m) = (&self.modules[a], &self.modules[m]);
        let rest = a.name.strip_prefix(m.name.as_str());
        a.package == m.package && (m.name.is_empty() || rest.is_some_and(|r| r.is_empty() || r.starts_with('.')))
    }
    /// Is module `m` in another package than the one being resolved?
    fn is_outside(&self, m: usize) -> bool {
        let package = self.modules[m].package;
        package.is_some() && (self.as_user || package != self.modules[self.at].package)
    }

    /// What the checker needs to know about private fields and methods.
    fn interfaces(&self) -> Vec<Interface> {
        let mut out = Vec::new();
        let mut packages: HashMap<Option<usize>, Arc<[Span]>> = HashMap::new();

        for (m, module) in self.modules.iter().enumerate() {
            let ranges = |of: &dyn Fn(usize) -> bool| -> Vec<Span> {
                let modules = (0..self.modules.len()).filter(|a| of(*a));
                modules.flat_map(|a| self.modules[a].ranges()).chain(self.written_for_types.clone()).collect()
            };
            let package = packages
                .entry(module.package)
                .or_insert_with(|| ranges(&|a| self.modules[a].package == module.package).into())
                .clone();
            let Some(l) = &module.interface else {
                // Other packages see nothing of it.
                if module.package.is_some_and(|p| p > 0) {
                    let types = module.declared.iter().filter(|(_, item)| **item != Item::Value);
                    let types = types.map(|(n, _)| (module.full(n), Listed::default())).collect();
                    out.push(Interface { inside: package, types, ..Interface::default() });
                }

                continue;
            };
            let inside = ranges(&|a| self.within(a, m)).into();
            let types = l.types.iter().map(|(n, t)| (module.full(n), t.clone())).collect();
            let functions = l.names.iter().map(|n| module.full(n)).collect();
            out.push(Interface { file: l.file.clone(), inside, package, types, functions });
        }

        out
    }

    /// Read the files of the module's `mod` lines, and of theirs.
    fn load_mods(&mut self, at: usize) {
        let mods: Vec<(String, Span)> = self.modules[at]
            .items
            .iter()
            .filter_map(|s| if let Stmt::Mod { name, span } = s { Some((name.clone(), span.clone())) } else { None })
            .collect();
        for (name, span) in mods {
            let file = snake(&name);
            let path = self.modules[at].dir.join(format!("{file}.nz"));

            if self.modules[at].declared.contains_key(&name) {
                let message = format!("the module `{name}` has the name of something else in this file");
                let help = format!("give the module another name, and its file `{file}.nz` too");
                self.error("duplicate-name", &span, message, Some(help));
                continue;
            }

            if self.modules[at].mods.contains_key(&name) {
                self.error("duplicate-name", &span, format!("`{name}` is declared twice in this file"), None);
                continue;
            }

            let text = match self.read(&path) {
                Ok(t) => t,
                Err(e) => {
                    // `Unsupported` is a browser, which has no files.
                    let missing = matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::Unsupported);

                    let message = if missing {
                        format!("there is no file `{}` for the module `{name}`", path.display())
                    } else {
                        format!("cannot read `{}`: {e}", path.display())
                    };

                    let folder = self.modules[at].dir.join(&file);
                    let help = (missing && folder.is_dir())
                        .then(|| {
                            let (folder, path) = (folder.display(), path.display());
                            format!("make `{path}`, with a `mod` line for each file in `{folder}` that you want to use")
                        })
                        .or_else(|| {
                            if !missing || at != 0 {
                                return None;
                            }
                            let root = Path::new(self.sources.locate(&self.modules[0].range).0);
                            let stem = root.file_stem()?;
                            let nested = self.modules[0].dir.join(stem).join(format!("{file}.nz"));
                            nested.is_file().then(|| {
                                format!(
                                    "`{}` is there because this file is a submodule: a crate starts at `lib.nz`, \
                                     so move the library into a package of its own",
                                    nested.display()
                                )
                            })
                        });

                    self.error("missing-module", &span, message, help);
                    continue;
                }
            };

            let interface = self.interface(&path, &span);
            let full = self.modules[at].full(&name);
            let full = if full == "Time" { format!("{OWN}{full}") } else { full };
            let dir = self.modules[at].dir.join(&file);
            let package = self.modules[at].package;
            let m = self.add(&full, path.to_string_lossy().into_owned(), &text, dir, package, interface);
            let target_start = self.modules[m].range.start;
            self.mod_targets.push((span, target_start..target_start));
            self.modules[at].mods.insert(name, m);
            self.load_mods(m);
        }
    }

    /// The text of a file: the one that is being edited, or else the one on the
    /// disk.
    fn read(&self, path: &Path) -> std::io::Result<String> {
        let edited = self.edited.iter().find(|(file, _)| same_file(file, &path.to_string_lossy()));

        match edited {
            None => std::fs::read_to_string(path),
            Some((_, text)) if text == NOT_THERE => Err(std::io::ErrorKind::NotFound.into()),
            Some((_, text)) => Ok(text.clone()),
        }
    }
    /// The path and text of the `.nzi` next to a `.nz` file, if there is one.
    fn interface(&mut self, path: &Path, span: &Span) -> Option<(String, String)> {
        let nzi = path.with_extension("nzi");

        match self.read(&nzi) {
            Ok(text) => Some((nzi.to_string_lossy().into_owned(), text)),
            Err(e) => {
                // `Unsupported` is a browser, which has no files.
                if !matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::Unsupported) {
                    self.error("missing-module", span, format!("cannot read `{}`: {e}", nzi.display()), None);
                }

                None
            }
        }
    }

    // ------------------------------------------------------------- packages

    /// The files of each package, with those that see its traits: its own, and those of the
    /// packages that use it.
    fn areas(&self) -> Vec<Area> {
        let all = self.packages.as_ref().map_or(&[][..], |p| &p.all);
        let count = self.modules.iter().filter_map(|m| m.package).max().map_or(0, |last| last + 1);

        let area = |of: usize| {
            let mut seen_by = vec![of];
            let mut i = 0;

            while let Some(&used) = seen_by.get(i) {
                let users = (0..all.len()).filter(|p| all[*p].uses.iter().any(|(_, u)| *u == used));
                let more: Vec<usize> = users.filter(|p| !seen_by.contains(p)).collect();
                seen_by.extend(more);
                i += 1;
            }

            let files = |is_one: &dyn Fn(usize) -> bool| -> Vec<Span> {
                self.modules.iter().filter(|m| m.package.is_some_and(is_one)).flat_map(Module::ranges).collect()
            };
            Area { files: files(&|p| p == of), seen_by: files(&|p| seen_by.contains(&p)).into() }
        };
        (0..count).map(area).collect()
    }

    fn packages(&mut self) -> &Packages {
        if self.packages.is_none() {
            let found = Packages::of(Path::new(&self.program)).unwrap_or_else(|((message, help), line)| {
                let start = self.sources.add(line.file, &line.text);
                self.error("package", &(start + line.at.start..start + line.at.end), message, help);
                self.has_package_error = true;
                Packages::default()
            });
            self.packages = Some(found);
        }

        self.packages.as_ref().expect("it was just found")
    }

    /// The module that the package `Shop` starts at, if the module being
    /// resolved can use one of that name.
    fn package(&mut self, name: &str, span: &Span) -> Option<usize> {
        let own = self.modules[self.at].package?;
        let packages = self.packages();
        let at = packages.all.get(own)?.uses.iter().find(|(n, _)| n == name)?.1;

        if let Some(m) = self.roots.get(&at) {
            return Some(*m);
        }

        let dir = PathBuf::from(packages::shown(&self.packages().all[at].folder)).join("src");
        let path = dir.join("lib.nz");
        let text = self.read(&path).unwrap_or_else(|e| {
            let message = format!("the package `{name}` can't be used: `{}`: {e}", path.display());
            self.error("package", span, message, Some("a library starts at `src/lib.nz`".into()));
            String::new()
        });
        let interface = self.interface(&path, span);

        if interface.is_none() {
            let message = format!("the package `{name}` has no `src/lib.nzi`, so nothing in it is public");
            let help = "list there what other packages can use, as in `use Crate.Order.Order`";
            self.error("package", span, message, Some(help.into()));
        }

        let is_free = |l: &Self, name: &str| {
            !is_taken(name) && !l.modules[0].declared.contains_key(name) && l.modules.iter().all(|m| m.name != name)
        };
        let others = (1..).map(|n| if n == 1 { format!("Package.{name}") } else { format!("Package{n}.{name}") });
        let mut names = std::iter::once(name.to_string()).chain(others);
        let full = names.find(|name| is_free(self, name)).expect("there is always another number");
        let m = self.add(&full, path.to_string_lossy().into_owned(), &text, dir, Some(at), interface);
        self.roots.insert(at, m);
        self.load_mods(m);
        Some(m)
    }

    fn package_like(&mut self, name: &str) -> Option<String> {
        let own = self.modules[self.at].package?;
        let uses = self.packages().all.get(own)?.uses.iter().map(|(n, _)| n);
        let mut near = uses.filter(|n| n.eq_ignore_ascii_case(name) || n.starts_with(name) || name.starts_with(*n));
        near.next().cloned()
    }

    /// `name` of module `m`, for the module being resolved.
    fn step(&mut self, m: usize, name: &str, span: &Span) -> Option<Target> {
        let shown = self.modules[m].interface.as_ref().and_then(|l| l.shown.get(name).cloned());

        // `use Crate.Order.Order` in `lib.nzi` is `Shop.Order` outside.
        if let Some((path, line)) = shown.filter(|_| self.is_outside(m) && self.is_root(m)) {
            let (at, as_user) = (std::mem::replace(&mut self.at, m), std::mem::take(&mut self.as_user));
            let found = self.used(&path, &line);
            (self.at, self.as_user) = (at, as_user);
            return found;
        }

        let found = self.inside(m, name)?;

        if matches!(found, Target::Module(block) if self.modules[block].is_c) {
            let message = format!("only the file with this `extern` block can use `{name}`");
            let help = "write a function there that calls what you need".to_string();
            self.error("private", span, message, Some(help));
            return Some(found);
        }

        self.visible(m, name, span);
        Some(found)
    }
    fn is_root(&self, m: usize) -> bool {
        m == 0 || self.roots.values().any(|root| *root == m)
    }
    /// The first module of the package that the module being resolved is in.
    fn root(&self) -> usize {
        self.modules[self.at].package.and_then(|p| self.roots.get(&p)).copied().unwrap_or(0)
    }

    fn std(&mut self, name: &str) -> Option<usize> {
        let (name, _, text, nzi) = STD.iter().find(|s| s.0 == name)?;

        if let Some(m) = self.loaded_std.get(name) {
            self.uses_std.insert((self.at, *m));
            return Some(*m);
        }

        // Its items are `Json.parse`, unless the program has a `Json` too.
        let taken = self.modules.iter().any(|m| m.name == *name) || self.modules[0].declared.contains_key(*name);
        // The language itself knows `Time.Duration`, so the program's own `Time` has another name.
        let taken = taken && *name != "Time";
        let full = if taken { format!("Nozomi.{name}") } else { name.to_string() };
        let m = self.add(
            &full,
            format!("std/{}.nz", snake(name)),
            text,
            PathBuf::new(),
            None,
            Some((format!("std/{}.nzi", snake(name)), nzi.to_string())),
        );
        self.loaded_std.insert(name, m);
        self.uses_std.insert((self.at, m));
        Some(m)
    }
    /// The type `Order` of the module `Order`: `Order.new` is the type's, unless
    /// the module has a `new` too.
    fn main_type(&self, m: usize) -> Option<Target> {
        let module = &self.modules[m];
        let name = self.name_of(m);

        let Some(item) = module.declared.get(name) else { return self.shown_type(m, name) };
        (*item != Item::Value).then(|| Target::Item(module.full(name), *item))
    }

    /// The type that the `lib.nzi` of a package shows: `use Crate.Order.Order`.
    fn shown_type(&self, m: usize, name: &str) -> Option<Target> {
        let (path, _) = self.modules[m].interface.as_ref()?.shown.get(name)?;
        let mut found = Target::Module(m);

        for name in &path[1..] {
            let Target::Module(m) = found else { return None };
            found = self.inside(m, name)?;
        }

        match found {
            Target::Module(m) => self.main_type(m),
            Target::Item(_, item) => (item != Item::Value).then_some(found),
            Target::RustModule(_) => None,
        }
    }

    /// Where the modules are that only `std/core` uses, and `std/core` itself.
    fn only_built(&self) -> Vec<Span> {
        let used: HashSet<usize> = self.uses_std.iter().map(|(_, m)| *m).collect();
        let is_core = |m: usize| CORE.iter().any(|c| c.0 == self.modules[m].name);
        let mut is_needed: Vec<bool> = (0..self.modules.len()).map(|m| !used.contains(&m) && !is_core(m)).collect();
        let mut finds_more = true;

        while finds_more {
            finds_more = false;

            for (at, m) in &self.uses_std {
                if is_needed[*at] && !is_needed[*m] {
                    is_needed[*m] = true;
                    finds_more = true;
                }
            }
        }

        let modules = self.modules.iter().zip(is_needed);
        modules.filter(|(_, is_needed)| !is_needed).map(|(m, _)| m.range.clone()).collect()
    }

    fn add_std_methods(&mut self) {
        for (name, text) in STD_METHODS {
            if self.loaded_methods.contains(name) {
                continue;
            }

            if method_names(text).any(|name| self.members.contains(name)) {
                self.loaded_methods.insert(name);
                self.add(
                    &format!("Nozomi.{name}"),
                    format!("std/{}.nz", snake(name)),
                    text,
                    PathBuf::new(),
                    None,
                    None,
                );
            }
        }
    }

    /// Adds the modules of `std/core` that the program seems to need. Those use the others.
    fn add_core(&mut self) {
        let types = [("Map", CORE_MAP), ("Vector", CORE_VECTOR), ("String", CORE_STRING)];
        let needed = types.map(|(of, core)| (core, self.seems_to_need(of)));

        for (name, path, text) in CORE {
            let is_there = self.modules.iter().any(|m| m.name == *name);

            if !is_there && needed.contains(&(name, true)) {
                self.add(name, path.to_string(), text, PathBuf::new(), None, None);
            }
        }
    }

    /// Does a file name this type, or call a method that a value of it has or that gives one?
    fn seems_to_need(&self, of: &str) -> bool {
        // The library's own files say little: they name types that this program doesn't use.
        let is_method_file = |m: &Module| self.loaded_methods.iter().any(|n| m.name == format!("Nozomi.{n}"));
        let files = self.modules.iter().filter(|m| core_file_of(&m.name).is_none() && !is_method_file(m));
        let mut files = files.flat_map(Module::ranges);

        // Almost each program has a text, and most methods of others don't make one.
        let is_named = match of {
            "String" => files.any(|file| self.sources.text(&file).contains("String.")),
            _ => files.any(|file| self.sources.text(&file).contains(of)) || self.members.iter().any(|m| gives(of, m)),
        };

        is_named || of != "Map" && built_in_methods(of).any(|name| self.members.contains(name))
    }

    fn line_end(&self, at: usize) -> usize {
        let text = &self.sources.text;
        text[at..].find('\n').map_or(text.len(), |end| at + end)
    }

    /// The statements of a script become its `main`.
    fn script(&mut self, items: &mut Vec<Stmt>) {
        let is_item = |s: &mut Stmt| !matches!(s, Stmt::Const { .. }) && !crate::ast::is_item(s);
        let statements: Vec<Stmt> = items.extract_if(.., is_item).collect();
        let Some(last) = statements.last().map(stmt_span) else { return };
        let has_main = items.iter().any(|s| matches!(s, Stmt::Fns { fns, .. } if fns.iter().any(|f| f.name == "main")));

        if has_main {
            let mut reported_foreign = false;
            for stmt in &statements {
                if let Stmt::Expr(Expr { kind: ExprKind::Call(f, args), .. }) = stmt {
                    if let ExprKind::Name(n) = &f.kind {
                        if n == "package" {
                            self.error(
                                "syntax",
                                &f.span,
                                "a `.nz` file needs no `package` declaration".into(),
                                Some("each file is its own module; remove this line".into()),
                            );

                            if let Some(e) = self.errors.last_mut() {
                                e.fix = Fix::replace(Applies::Machine, stmt_span(stmt), "");
                            }

                            reported_foreign = true;
                            continue;
                        }
                        if n == "import" || n == "from" {
                            self.error(
                                "syntax",
                                &f.span,
                                format!("imports use `use`, not `{n}`"),
                                Some(nozomi_syntax::parser::IMPORT_HELP.into()),
                            );

                            // What `math` has are methods here.
                            let is_standard = |name: &str| nozomi_syntax::parser::STANDARD_OF_PYTHON.contains(&name);
                            let is_plain =
                                args.iter().all(|a| matches!(&a.value.kind, ExprKind::Name(m) if is_standard(m)));

                            if let Some(e) = self.errors.last_mut().filter(|_| n == "import" && is_plain) {
                                e.fix = Fix::replace(Applies::Machine, stmt_span(stmt), "");
                            }

                            reported_foreign = true;
                            continue;
                        }
                    }
                }
            }
            // What can't be read isn't surely a statement.
            let is_read = |s: &Span| {
                let rest = s.end..self.line_end(s.end);
                !self.errors.iter().any(|e| e.code == "syntax" && rest.contains(&e.span.start))
            };
            let first = statements.iter().map(stmt_span).find(is_read);
            let Some(first) = first.filter(|_| !reported_foreign) else { return };
            self.error(
                "statement-beside-main",
                &first,
                "this file has a `main`, so nothing runs outside its functions".into(),
                Some("put this in `main`, or make it a `const`".into()),
            );
            let edits = statements.iter().map(as_const).collect::<Option<Vec<Edit>>>();

            if let Some(e) = self.errors.last_mut().filter(|e| e.code == "statement-beside-main") {
                e.fix = edits.map(|edits| Fix { applies: Applies::Maybe, edits });
            }

            return;
        }

        // Those of a module come first, and have an error already.
        let file = self.sources.file(last.start);
        let mut starts = statements.iter().map(|s| stmt_span(s).start);
        let start = starts.find(|at| (file.start..=file.end).contains(at)).unwrap_or(last.start);
        let span = start..last.end;
        let main = function("main", Expr { kind: ExprKind::Block(statements), span });
        items.push(Stmt::Fns { rec: false, fns: vec![main] });
    }

    // ------------------------------------------------------------- names

    /// `name` inside module `m`.
    fn inside(&self, m: usize, name: &str) -> Option<Target> {
        let module = &self.modules[m];

        if let Some(item) = module.declared.get(name) {
            return Some(Target::Item(module.full(name), *item));
        }

        module.mods.get(name).map(|m| Target::Module(*m))
    }

    /// What a name means that isn't a local one.
    fn global(&mut self, name: &str, span: &Span) -> Option<Target> {
        // After `mod Order` and `use Crate.Order.Order`, `Order` is the type.
        if let Some(t) = self.uses.get(name) {
            self.unused.remove(name);
            return Some(t.clone());
        }

        if let Some(t) = self.inside(self.at, name) {
            return Some(t);
        }

        if self.is_left_out(name) {
            return None;
        }

        self.from_stars(name, span).or_else(|| self.from_library(name, span))
    }

    /// Can it be from a crate that nothing is known of yet?
    fn is_left_out(&self, name: &str) -> bool {
        self.left_out_crates && [name, EVERYTHING].iter().any(|n| self.left_out.contains(&(self.at, n.to_string())))
    }
    fn leave_out(&mut self, path: &[String]) {
        if let (true, [first, .., last]) = (self.left_out_crates, path) {
            if first == "Rust" {
                self.left_out.insert((self.at, last.clone()));
            }
        }
    }

    /// The library's names that need no `use`.
    fn from_library(&mut self, name: &str, span: &Span) -> Option<Target> {
        if STD.iter().any(|s| s.0 == name && s.1) {
            let m = self.std(name)?;
            return Some(Target::Module(m));
        }

        let (_, module) = STD_NAMES.iter().find(|n| n.0 == name)?;

        if !STD.iter().any(|s| s.0 == *module && s.1) {
            let used = self.uses.get(*module).cloned().or_else(|| self.from_stars(module, span));
            let m = *self.loaded_std.get(module)?;

            // `Pool` is a type in the module `Pool`, and `Test` is only a module.
            let is_used = match used? {
                Target::Item(name, _) => name == self.modules[m].name,
                Target::Module(module) => module == m,
                Target::RustModule(_) => false,
            };

            if !is_used {
                return None;
            }

            self.unused.remove(*module);
        }

        let m = self.std(module)?;
        self.inside(m, name)
    }

    /// What the `use Crate.Order.*` lines say a name is. A file's own names and
    /// those it uses one by one come before these.
    fn from_stars(&mut self, name: &str, span: &Span) -> Option<Target> {
        if self.stars.is_empty() {
            return None;
        }

        let mut found: Vec<(Target, String)> = Vec::new();

        for i in 0..self.stars.len() {
            let from = self.stars[i].from.clone();

            if let Some(t) = self.from_place(&from, name, span) {
                self.stars[i].is_used = true;
                found.push((t, format!("{}.{name}", self.stars[i].path)));
            }
        }

        let (first, path) = found.first().cloned()?;
        self.uses.insert(name.to_string(), first.clone());

        if is_built_in(name) {
            let message = format!("`{name}` can be the language's own or `{path}`");
            let help = format!("say which one: add `use Nozomi.{name}` or `use {path}`");
            self.error("duplicate-name", span, message, Some(help));
            return Some(first);
        }

        if let Some(t) = self.from_library(name, span) {
            let module = STD_NAMES.iter().find(|n| n.0 == name).map(|n| format!("{}.", n.1)).unwrap_or_default();
            found.push((t, format!("Nozomi.{module}{name}")));
        }

        if let Some((_, other)) = found.iter().find(|(t, _)| *t != first) {
            let message = format!("`{name}` can be `{path}` or `{other}`");
            let help = format!("say which one: add `use {path}` or `use {other}`");
            self.error("duplicate-name", span, message, Some(help));
        }

        Some(first)
    }

    /// The public `name` in a place, if it has one.
    fn from_place(&mut self, from: &Place, name: &str, span: &Span) -> Option<Target> {
        match from {
            Place::Library => {
                STD.iter().find(|s| s.0 == name)?;
                let m = self.std(name)?;
                Some(Target::Module(m))
            }
            Place::Module(m) => {
                let is_shown = self.modules[*m].interface.as_ref().is_some_and(|l| l.shown.contains_key(name));
                let is_shown = is_shown && self.is_outside(*m) && self.is_root(*m);
                let is_there = is_shown || self.inside(*m, name).is_some() && self.is_visible(*m, name);
                is_there.then(|| self.step(*m, name, span)).flatten()
            }
            Place::Rust(module) => {
                let krate = module.path.first()?;
                let is_there = self.importer(krate)?.has(module, name);
                let names: Vec<&str> = module.path.iter().map(String::as_str).chain([name]).collect();
                is_there.then(|| self.rust_path(&names, span)).flatten().map(|(t, _)| t)
            }
        }
    }

    fn is_local(&self, name: &str) -> bool {
        self.locals.iter().any(|s| s.contains(name))
    }

    /// The module or item a dotted path means, and how many names of the
    /// path that took: 2 of the 3 in `Order.Status.Shipped`.
    fn path(&mut self, names: &[&str], span: &Span) -> Option<(Target, usize)> {
        let found = self.any_path(names, span)?;

        if let Target::Item(full, _) = &found.0 {
            if let Some(text) = text_name(full) {
                self.rust_error(span, only_in_brackets(text));
                return None;
            }
        }

        Some(found)
    }
    /// Also one that is a type only in the brackets of a Rust type.
    fn any_path(&mut self, names: &[&str], span: &Span) -> Option<(Target, usize)> {
        if names[0] == "Rust" && names.len() > 1 {
            let (t, used) = self.rust_path(&names[1..], span)?;
            return Some((t, used + 1));
        }

        let Some(first) = self.start(names, span) else {
            // A word of the language needs no `use`, also if a module has the same name.
            // Only a trait has nothing after a dot: `Copy.twice` is from a module.
            let is_own = is_built_in(names[0]);
            let is_from_module = names.len() > 1 && crate::check::STD_TRAITS.contains(&names[0]);

            if !is_own || is_from_module {
                self.suggest(names, span);
                self.note_unknown_name(names, span);
            }

            return None;
        };
        let found = self.follow(first, names, span);
        self.as_user = false;
        found
    }

    /// What a path starts with. In an example, `Pricing.parse` is the `parse` of the package
    /// `pricing` itself, as in the programs that use it.
    fn start(&mut self, names: &[&str], span: &Span) -> Option<Target> {
        if !self.is_own_package(names[0]) {
            return self.global(names[0], span);
        }

        let root = self.root();
        let shows = |name: &&str| self.modules[root].interface.as_ref().is_some_and(|l| l.shown.contains_key(*name));
        let has = names.get(1).is_some_and(|name| self.inside(root, name).is_some() || shows(name));

        // The package `time` can still use the library's `Time` in an example.
        let other = if has { None } else { self.global(names[0], span) };
        self.as_user = other.is_none();
        other.or(Some(Target::Module(root)))
    }

    /// Is this the name of the package being tested, in an example of its docs?
    fn is_own_package(&mut self, name: &str) -> bool {
        if !self.is_in_example || !Path::new(&self.program).ends_with("lib.nz") {
            return false;
        }

        if self.own_name.is_none() {
            self.own_name = self.packages().all.first().and_then(packages::Package::name_in_code);
        }

        self.own_name.as_deref() == Some(name)
    }

    /// The name of a module without the one around it. A program has none, and a package has its own.
    fn name_of(&self, m: usize) -> &str {
        match self.modules[m].name.as_str() {
            "" => self.own_name.as_deref().unwrap_or_default(),
            name => short_name(name),
        }
    }

    /// What a path means that starts with this.
    fn follow(&mut self, mut t: Target, names: &[&str], span: &Span) -> Option<(Target, usize)> {
        let mut used = 1;

        if let Target::RustModule(module) = &t {
            if names.len() > 1 {
                let whole: Vec<&str> = module.iter().map(String::as_str).chain(names[1..].iter().copied()).collect();
                let (t, used) = self.rust_path(&whole, span)?;
                return Some((t, used + 1 - module.len()));
            }
        }

        while let Target::Module(m) = t {
            let Some(next) = names.get(used) else { break };
            let Some(found) = self.step(m, next, span) else {
                if self.main_type(m).is_some() {
                    break;
                }

                let module = &self.modules[m].name;
                let module = match self.is_root(m) {
                    true => format!("package `{}`", self.name_of(m)),
                    false => format!("module `{module}`"),
                };
                let listed = |d: &String| self.modules[m].interface.as_ref().is_none_or(|l| l.names.contains(d));
                let names_in = || self.modules[m].declared.keys().filter(|d| listed(d));
                let is_like =
                    |d: &&String| d.eq_ignore_ascii_case(next) || d.starts_with(next) || next.starts_with(d.as_str());
                let near = crate::check::nearest(next, names_in().map(String::as_str)).map(String::from);
                let near = near.or_else(|| names_in().find(is_like).cloned());
                let is_io = *next == "Error" && matches!(self.modules[m].name.as_str(), "Fs" | "Env" | "Path");
                let others = function_of_others(&self.modules[m].name, next).filter(|_| self.modules[m].std());

                let is_whole = self.in_type.is_some() || self.sources.text(span) == names.join(".");
                let moved = self.in_another_module(names, used, span).filter(|_| !self.modules[m].std());
                let is_moved = moved.is_some();

                let (help, fix) =
                    match near {
                        _ if let Some((help, fix)) = moved => (Some(help), fix),
                        _ if let Some((words, own)) = others => {
                            let right = |own| [&names[..used], &[own], &names[used + 1..]].concat().join(".");
                            let fix = own.and_then(|own| Fix::replace(Applies::Maybe, span.clone(), right(own)));
                            (
                                Some(words.map_or_else(
                                    || format!("it is called `{}`", own.unwrap_or_default()),
                                    String::from,
                                )),
                                fix,
                            )
                        }
                        Some(n) => {
                            let right = [&names[..used], &[&n], &names[used + 1..]].concat().join(".");
                            (Some(format!("did you mean `{n}`?")), Fix::replace(Applies::Maybe, span.clone(), right))
                        }
                        None if is_io && names.len() == used + 1 => {
                            let help = "the error of files and folders is `Io.Error`".to_string();
                            (Some(help), Fix::replace(Applies::Machine, span.clone(), "Io.Error"))
                        }
                        None if self.modules[m].std() => {
                            let name = self.modules[m].name.strip_prefix("Nozomi.").unwrap_or(&self.modules[m].name);
                            (Some(format!("`nozomi guide {name}` shows what it has")), None)
                        }
                        None => {
                            let mut all: Vec<String> = names_in().map(|name| format!("`{name}`")).collect();
                            all.sort();
                            let help = format!("it has {}", crate::check::few(&all));
                            (Some(help).filter(|_| !all.is_empty()), None)
                        }
                    };
                let before = self.errors.len();
                self.error("unknown-name", span, format!("the {module} has no `{next}`"), help);

                if let Some(e) = self.errors.get_mut(before) {
                    e.fix = fix.filter(|_| is_whole || is_moved);
                }

                return None;
            };
            t = found;
            used += 1;
        }

        if let Target::Module(m) = t {
            if let Some(main) = self.main_type(m) {
                let name = self.name_of(m).to_string();

                if self.modules[m].declared.contains_key(&name) {
                    self.visible(m, &name, span);
                }

                t = main;
            }
        }

        Some((t, used))
    }

    /// `deriving Rust.serde.Serialize`
    fn rust_derives(&mut self, name: &str, deriving: &[String], is_generic: bool, span: &Span, attrs: &[Attribute]) {
        let (short, mut helpers) = (short_name(name), HashSet::new());
        let mut paths = Vec::new();
        let mut for_text = (Vec::new(), HashSet::new());

        for full in deriving {
            let path: Vec<&str> = full.split('.').collect();

            if crate::check::STD_TRAITS.contains(&full.as_str()) {
                self.global(full, span);
                continue;
            }

            if path.len() < 3 || path[0] != "Rust" {
                continue;
            }

            let Some(rust) = self.importer(path[1]) else { return };

            let mut own = HashSet::new();

            match rust.derive(&path[1..], (!is_generic).then_some(name), span, &mut own) {
                Ok(path) if paths.contains(&path) => {}
                Ok(path) => {
                    if ["::Error", "::Display", "::Debug"].iter().any(|end| path.ends_with(end)) {
                        for_text.0.push(path.clone());
                        for_text.1.extend(own.iter().cloned());
                    }

                    paths.push(path);
                }
                Err(problem) => self.rust_error(span, problem),
            }

            helpers.extend(own);
        }

        let mut attributes = HashMap::<_, Vec<_>>::new();

        for a in attrs {
            let text = self.sources.text(&a.span).trim_end();

            let rust = if let Some(doc) = text.strip_prefix("///") {
                format!("#[doc = {doc:?}]")
            } else {
                let key = text.trim_start_matches("#[").split(['(', ']', '=', ' ']).next().unwrap_or_default();

                if key == "derive" {
                    self.attribute(&a.span, true);
                    continue;
                }

                if paths.is_empty() {
                    // If it has one, that is the error.
                    if !deriving.iter().any(|d| d.starts_with("Rust.")) {
                        let help = "it belongs to one, as `#[serde(…)]` does to `deriving Rust.serde.Serialize`";
                        let message = format!("`{short}` needs a Rust derive for `{key}`");
                        self.error("unsupported", &a.span, message, Some(help.into()));
                    }

                    continue;
                }

                if !helpers.contains(key) || matches!(key, "repr" | "cfg" | "cfg_attr" | "path" | "no_mangle") {
                    let help = "only helper attributes declared by a Rust derive are allowed on its Rust type";
                    self.error(
                        "unknown-name",
                        &a.span,
                        format!("no Rust derive of `{short}` accepts `{key}`"),
                        Some(help.into()),
                    );
                    continue;
                }

                if let Some(dot) = dot_in_path(text) {
                    let at = a.span.start + dot;
                    let help = "an attribute is code of Rust: write `::` between the type and the variant";
                    self.error("rust-crate", &(at..at + 1), "Rust has no `.` in a path".into(), Some(help.into()));

                    if let Some(e) = self.errors.last_mut() {
                        e.fix = Fix::replace(Applies::Machine, at..at + 1, "::");
                    }

                    continue;
                }

                if let Some((key, at)) = self.own_value_in(text) {
                    let message = format!("Rust can't find `{}`: it is a name of Nozomi", &text[at.clone()]);
                    let help = match key {
                        "default" => "write `#[serde(default)]` above the struct, and the value in its `impl Default`",
                        "default_value_t" => "write the value itself",
                        _ => "do its work on the field later, or put it into a crate of your own in Rust",
                    };
                    let at = a.span.start + at.start..a.span.start + at.end;
                    self.error("rust-crate", &at, message, Some(help.into()));
                    continue;
                }

                text.to_string()
            };

            attributes.entry(a.member.clone()).or_default().push((rust, a.span.clone()));
        }

        if !paths.is_empty() {
            self.derives.insert(
                name.to_string(),
                Derives { paths, attributes, for_text, causes: HashSet::new(), span: span.clone(), is_hidden: false },
            );
        }
    }
    /// The full name of Nozomi's own `Duration`.
    fn duration(&mut self) -> String {
        let time = self.std("Time").expect("a module of the library");
        self.modules[time].full("Duration")
    }

    /// What reads this Rust crate, unless they can't be built.
    fn importer(&mut self, of: &str) -> Option<&mut Importer> {
        // To read Rust's library for the first time takes long too.
        if self.without_crates && (of != "std" || !StdDocs::are_kept()) {
            self.left_out_crates = true;
            self.uses_crates |= of != "std";
            return None;
        }

        if self.rust.is_none() {
            let others = self.packages().others();
            // A crate can give a `Duration` to a program that names none.
            let duration = self.duration();
            let (crates_for, read) = (self.crates_for.clone(), std::mem::take(&mut self.read));
            self.rust = Some(Importer::new(&self.program, others, crates_for, read, duration));
        }

        let rust = self.rust.as_mut()?;
        (!rust.failed).then_some(rust)
    }

    /// Where Rust awaits a function, `Time.sleep` and `within` need the Tokio of the package, also if
    /// no code names a crate.
    fn load_crates(&mut self, span: &Span) {
        let others = self.packages().others();

        if !Package::lists_crates(Path::new(&self.program), &others) {
            return;
        }

        if let Some(Err(problem)) = self.importer("").map(Importer::load) {
            self.rust_error(span, problem);
        }
    }

    fn rust_error(&mut self, span: &Span, (message, help): Problem) {
        let help = help.or_else(|| self.rust.as_ref()?.newer_docs.clone());

        let is_unlisted = message.starts_with(crate::rust_crates::UNLISTED);

        if is_unlisted && self.is_said(span, &message, help.as_deref()) {
            return;
        }

        self.error("rust-crate", span, message, help);
    }

    /// One error is enough for a crate or a package that is missing. Is there one?
    fn is_said(&mut self, span: &Span, message: &str, help: Option<&str>) -> bool {
        let places = self.unlisted.entry(message.into()).or_default();
        places.insert(span.start);
        let Some(e) = self.errors.iter_mut().find(|e| e.message == message) else { return false };
        e.help = help.map(String::from);
        e.count_others(places.len() - 1);
        true
    }

    /// The item of a Rust crate that `regex.Regex.new` starts with.
    fn rust_path(&mut self, names: &[&str], span: &Span) -> Option<(Target, usize)> {
        let is_impl = self.is_impl;
        let rust = self.importer(names.first()?)?;
        rust.is_impl = is_impl;
        let found = rust.resolve(names, span);

        match found {
            Ok((Found::Function(full), used)) => Some((Target::Item(full, Item::Value), used)),
            Ok((Found::Struct(full), used)) => Some((Target::Item(full, Item::Struct), used)),
            Ok((Found::Type(full) | Found::Text(full), used)) => Some((Target::Item(full, Item::Type), used)),
            Ok((Found::Alias(full, generics, ty, open), used)) => {
                self.add_rust_alias(full.clone(), (generics, ty), open, span);
                Some((Target::Item(full, Item::Type), used))
            }
            Ok((Found::Module, used)) => {
                Some((Target::RustModule(names.iter().map(|n| n.to_string()).collect()), used))
            }
            Err(problem) => {
                let misspelt = rust.misspelt.take();
                let before = self.errors.len();
                self.rust_error(span, problem);

                if let (Some(e), Some((wrong, near))) = (self.errors.get_mut(before), misspelt) {
                    e.fix = Fix::rename_only(self.sources.text(span), span, &wrong, &near);
                }

                None
            }
        }
    }

    /// `deriving Serialize` after `use Rust.serde.Serialize`: a derive has its whole path. Goes on as
    /// if that were there.
    fn whole_derives(&mut self, deriving: &mut [String], span: &Span) {
        let lines = self.modules[self.at].use_lines.iter();
        let used: Vec<UsedName> = lines.flat_map(|(names, _)| names).filter(|u| u.path[0] == "Rust").cloned().collect();

        for name in deriving.iter_mut().filter(|name| !DERIVABLE.contains(&name.as_str())) {
            let Some(UsedName { path, span: line }) = used.iter().find(|used| used.path.last() == Some(name)) else {
                continue;
            };
            let short = std::mem::replace(name, path.join("."));

            // The error of the `use` says it too, and is only known with the crates.
            if self.left_out_crates || self.errors.iter().any(|e| e.span == *line) {
                continue;
            }

            let help = format!("a derive of a Rust crate has its whole path: `deriving {name}`");
            self.error("unsupported", span, format!("`{short}` can't be derived"), Some(help));
            let at = self.derived_at(&short, span);

            if let (Some(at), Some(e)) = (at, self.errors.last_mut().filter(|e| e.span == *span)) {
                e.fix = Fix::replace(Applies::Machine, at, name.clone());
            }
        }
    }
    /// Where a type derives this name.
    fn derived_at(&self, name: &str, of: &Span) -> Option<Span> {
        let text = self.sources.text(of);
        let from = text.find(" deriving ")?;
        let is_end = |c: Option<char>| !c.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.'));
        let is_whole =
            |at: &usize| is_end(text[..*at].chars().next_back()) && is_end(text[at + name.len()..].chars().next());
        let at = text[from..].match_indices(name).map(|(at, _)| from + at).find(is_whole)?;
        Some(of.start + at..of.start + at + name.len())
    }

    /// `impl Rust.my_engine.System for Physics`
    fn rust_impl(&mut self, d: &mut ImplDef) {
        let last = crate::ast::type_last_name;
        let Some(tr) = d.trait_name.as_ref().and_then(last).filter(|tr| tr.starts_with("Rust.")) else { return };
        let krate = crate_of(&tr).to_string();
        let fns = d.items.iter().filter_map(|i| if let Stmt::Fns { fns, .. } = i { Some(fns) } else { None });
        let has_args = |t: &Type| matches!(t, Type::Path { args, .. } if !args.is_empty());
        let imp = Implemented {
            tr,
            of: last(&d.ty).unwrap_or_default(),
            is_generic: has_args(&d.ty),
            has_args: d.trait_name.as_ref().is_some_and(has_args),
            given: fns.flatten().map(|f| f.name.clone()).collect(),
            span: d.span.clone(),
        };

        if let Some(Err(problem)) = self.importer(&krate).map(|rust| rust.implement(imp)) {
            self.rust_error(&d.span, problem);
        }
    }

    /// An unknown name that is a module somewhere, or a package: say how to reach it.
    fn suggest(&mut self, names: &[&str], span: &Span) {
        let name = names[0];

        if self.is_left_out(name) {
            return;
        }

        // `use Crate.Order.*` leaves out what is private.
        let hidden = self.stars.iter().find_map(|s| match s.from {
            Place::Module(m) if self.inside(m, name).is_some() => Some(m),
            _ => None,
        });

        if let Some(m) = hidden {
            return self.visible(m, name, span);
        }

        let own = self.modules[self.at].package;
        let module = self.own_modules.get(name).copied().filter(|m| self.modules[*m].package == own);

        // Only `Rust.toml.from_str` works without a `use`.
        let is_there = |module: &str| match name {
            "Nozomi" => STD.iter().any(|s| s.0 == module),
            "Crate" => self.own_modules.contains_key(module),
            _ => false,
        };

        if let Some(last) = names.last().filter(|_| names.get(1).is_some_and(|m| is_there(m))) {
            let upper = names.iter().rposition(|n| n.starts_with(char::is_uppercase)).filter(|at| *at > 0);
            let (path, short) = upper.map_or((names, *last), |at| (&names[..=at], names[at]));
            // A name of this file comes first. Then the one of its module goes in front.
            let help = match self.inside(self.at, short) {
                None => Some((path, short.to_string())),
                Some(_) if path.len() > 2 => {
                    let (last, outer) = (path.len() - 1, &path[..path.len() - 1]);
                    Some((outer, format!("{}.{}", path[last - 1], path[last])))
                }
                Some(_) => None,
            };
            let help = help.map(|(path, short)| format!("add `use {}`, and write `{short}` here", path.join(".")));
            self.error("unknown-name", span, format!("`{name}` is not defined"), help);
            return;
        }

        // A module of the library can have the name too, and then the error names that one.
        if module.is_none() && !STD.iter().any(|s| s.0 == name) && self.is_elsewhere(name, span) {
            return;
        }

        let packages = self.packages();
        let uses = own.and_then(|own| packages.all.get(own)).is_some_and(|p| p.uses.iter().any(|(n, _)| n == name));

        let (line, help) = if let Some(m) = module {
            let line = format!("use Crate.{}", self.modules[m].name);
            let help = format!("add `{line}`");
            (line, help)
        } else if uses && names.len() > 1 {
            let line = format!("use {name}");
            let help = format!("it is a package: add `{line}`");
            (line, help)
        } else if STD.iter().any(|s| s.0 == name) {
            let line = format!("use Nozomi.{name}");
            let help = format!("it is in the standard library: add `{line}`");
            (line, help)
        } else if let Some(path) = self.rust_name(name).or_else(|| self.name_in_crates(name)) {
            let line = format!("use {path}");
            let own = nozomi_syntax::parser::own_of_rust(name).filter(|_| path.starts_with("Rust.std."));
            let own = own.map(|own| format!(". Nozomi's own is `{own}`")).unwrap_or_default();
            let help = format!("it is from Rust: add `{line}`{own}");
            (line, help)
        } else {
            return;
        };

        let fix = self.with_use_line(&line, span);
        self.error("unknown-name", span, format!("`{name}` is not defined"), Some(help));

        if let Some(e) = self.errors.last_mut().filter(|e| e.span == *span) {
            e.fix = fix;
        }
    }

    /// In a program with crates, `Rust.std.collections.VecDeque` for a `VecDeque` that another of its
    /// files uses, or that Rust itself has. If its own `use` line failed, that has an error already.
    fn rust_name(&self, name: &str) -> Option<String> {
        let own = &self.modules[self.at];

        if own.use_lines.iter().flat_map(|(names, _)| names).any(|used| used.path.last().is_some_and(|n| n == name)) {
            return None;
        }

        let files = self.modules.iter().filter(|m| m.package == own.package);
        let used = files.flat_map(|m| &m.use_lines).flat_map(|(names, _)| names).map(|used| used.path.join("."));
        let used: Vec<String> = used.filter(|path| path.starts_with("Rust.")).collect();
        let known = RUST_TYPES.iter().map(|path| format!("Rust.std.{path}")).filter(|_| !used.is_empty());
        used.iter().cloned().chain(known).find(|path| short_name(path) == name)
    }

    /// `Rust.sha2.Sha256` for a `Sha256` that a crate of `package.toml` has, if only one of them does.
    fn name_in_crates(&mut self, name: &str) -> Option<String> {
        let mut lines = self.modules[self.at].use_lines.iter().flat_map(|(names, _)| names);
        let is_used = lines.any(|used| used.path.last().is_some_and(|last| last == name));

        // `Self` comes here in right programs too, and reading every crate takes long.
        if self.without_crates || is_used || name == "Self" || !name.starts_with(char::is_uppercase) {
            return None;
        }

        let others = self.packages().others();

        if !Package::lists_crates(Path::new(&self.program), &others) {
            return None;
        }

        self.importer("")?.place_of(name)
    }

    /// Adds a `use` line to the file that `at` is in.
    fn with_use_line(&self, line: &str, at: &Span) -> Option<Fix> {
        let module = self.modules.iter().find(|m| m.range.contains(&at.start))?;

        let (place, gap, end) = match module.use_lines.first() {
            Some((_, first)) => (first.start, "", "\n"),
            None => {
                let text = self.sources.text(&module.range);
                // `#!/usr/bin/env -S nozomi run` stays the first line.
                let script = text.split_inclusive('\n').next().filter(|l| l.starts_with("#!")).map_or(0, str::len);
                // Below a comment that heads the file, if a blank line ends it.
                let head: usize =
                    text[script..].split_inclusive('\n').take_while(|l| l.starts_with("//")).map(str::len).sum();
                let head = script + head;

                let (after, gap) = match text[head..].starts_with('\n') {
                    true if head > 0 => (head + 1, ""),
                    _ => (script, if script > 0 { "\n" } else { "" }),
                };

                (module.range.start + after, gap, "\n\n")
            }
        };

        Fix::replace(Applies::Machine, place..place, format!("{gap}{line}{end}"))
    }

    /// What a `use` line of the module being resolved means.
    fn used(&mut self, path: &[String], span: &Span) -> Option<Target> {
        let bad = |l: &mut Self, message: String, help: &str| {
            l.error("unknown-name", span, message, Some(help.to_string()));
            None
        };
        let Some(last) = path.last().filter(|_| path.len() > 1) else {
            // The whole package, as a module of the library is used.
            if let Some(m) = self.package(&path[0], span) {
                return Some(Target::Module(m));
            }

            if self.has_package_error {
                return None;
            }

            let message = "a `use` path starts at `Crate`, `Nozomi`, `Rust` or a package".to_string();
            let help = match STD.iter().find(|s| s.0.eq_ignore_ascii_case(&path[0])) {
                _ if path[0].eq_ignore_ascii_case("http") => HTTP.into(),
                Some((name, true, ..)) => format!("`{name}` is in the library and needs no such line"),
                Some((name, ..)) => format!("write `use Nozomi.{name}` for the one in the library"),
                None => "write `use Crate.Order` for the module in `order.nz`".into(),
            };
            return bad(self, message, &help);
        };
        Some(match path[0].as_str() {
            "Crate" => self.used_in(self.root(), path, span)?,
            // Only the library itself can name these.
            "Nozomi" if self.modules[self.at].std() && path[1] == "Core" => {
                let name = path[..3].join(".");
                let m = self.modules.iter().position(|m| m.name == name).unwrap_or_else(|| {
                    let (_, path, text) = CORE.iter().find(|c| c.0 == name).expect("a module of `std/core`");
                    self.add(&name, path.to_string(), text, PathBuf::new(), None, None)
                });
                self.uses_std.insert((self.at, m));

                if path.len() > 3 {
                    self.inside(m, last)?
                } else {
                    Target::Module(m)
                }
            }
            "Nozomi" if path.len() == 2 && is_built_in(last) => {
                let value = crate::prelude::is_prelude_fn(last) || is_case(last);
                Target::Item(last.clone(), if value { Item::Value } else { Item::Type })
            }
            "Nozomi" => {
                let Some(m) = self.std(&path[1]) else {
                    let known: Vec<&str> = STD.iter().map(|s| s.0).collect();
                    let message = format!("the standard library has no `{}` yet", path[1]);
                    let is_http = path[1].eq_ignore_ascii_case("http");
                    let help = if is_http { HTTP.into() } else { format!("it has {}", known.join(", ")) };
                    let known = known.into_iter().filter(|_| !is_http).map(String::from).collect();
                    self.misspelt_use((path, 1), known, message, help, span);
                    return None;
                };

                match path.len() {
                    2 => Target::Module(m),
                    _ => match self.inside(m, last) {
                        Some(t) if path.len() == 3 => {
                            self.visible(m, last, span);
                            t
                        }
                        _ => {
                            let message = format!("`Nozomi.{}` has no `{}`", path[1], path[2..].join("."));
                            let known = if path.len() == 3 { self.names_of(m) } else { vec![] };
                            self.misspelt_use((path, 2), known, message, "see its file in `std/`".into(), span);
                            return None;
                        }
                    },
                }
            }
            "Rust" => {
                let names: Vec<&str> = path[1..].iter().map(|n| n.as_str()).collect();

                match self.rust_path(&names, span) {
                    Some((t, used)) if used == names.len() => t,
                    Some(_) => {
                        return bad(
                            self,
                            format!("`{last}` is inside a type, which `use` can't take apart"),
                            "use the type, and write the rest through it",
                        );
                    }
                    None => return None,
                }
            }
            first => {
                if let Some(m) = self.package(first, span) {
                    return self.used_in(m, path, span);
                }

                if self.has_package_error {
                    return None;
                }

                let is_std = first.eq_ignore_ascii_case("std");

                // `use Order.total`
                if !is_std && self.inside(self.root(), first).is_some() {
                    let right = format!("Crate.{}", path.join("."));
                    let at = self.sources.text(span).find(&format!(" {first}")).map(|at| span.start + at + 1);
                    let before = self.errors.len();
                    let message = format!("`{first}` isn't a place `use` can start from");
                    self.error("unknown-name", span, message, Some(format!("write `use {right}`")));

                    if let (Some(e), Some(at)) = (self.errors.get_mut(before), at) {
                        e.fix = Fix::insert(Applies::Machine, at, "Crate.");
                    }

                    return None;
                }

                let start = if is_std { "Nozomi" } else { "Crate" };
                let rest = if is_std { &path[1..] } else { path };

                let help = if first.eq_ignore_ascii_case("http") {
                    HTTP.to_string()
                } else if is_std {
                    format!("write `use {start}.{}`", rest.join("."))
                } else if let Some(near) = self.package_like(first) {
                    format!("did you mean the package `{near}`?")
                } else {
                    "a package needs a line under `[dependencies]` in `package.toml`".to_string()
                };

                // With two mistakes it is more likely a package, as in `Crafts`.
                let is_like = |start: &&str| !is_std && crate::arguments::distance(first, start) == 1;
                let known: Vec<String> =
                    ["Nozomi", "Crate", "Rust"].into_iter().filter(is_like).map(String::from).collect();
                let message = format!("`{first}` isn't a place `use` can start from");

                if !is_std && known.is_empty() && self.is_said(span, &message, Some(&help)) {
                    return None;
                }

                self.misspelt_use((path, 0), known, message, help, span);
                return None;
            }
        })
    }

    /// What `path` means, whose first name is that of the module `root`.
    fn used_in(&mut self, root: usize, path: &[String], span: &Span) -> Option<Target> {
        let is_root = |m: usize| m == root;
        let is_package = path[0] != "Crate";
        let mut t = Target::Module(root);

        for (i, name) in path.iter().enumerate().skip(1) {
            let Target::Module(m) = t else {
                let message = format!("`{name}` is inside a type, which `use` can't take apart");
                let help = "use the type, and write the rest through it".to_string();
                self.error("unknown-name", span, message, Some(help));
                return None;
            };

            if let Some(found) = self.step(m, name, span) {
                t = found;
                continue;
            }

            let (message, help) = if is_root(m) && !is_package {
                (format!("this program has no `{name}`"), format!("add `mod {name}` to the main file"))
            } else if is_root(m) {
                let help = format!("see what `src/lib.nzi` of the package lists");
                (format!("the package `{}` has no `{name}`", path[0]), help)
            } else {
                let help = "see what the module's file declares".to_string();
                (format!("the module `{}` has no `{name}`", path[1..i].join(".")), help)
            };

            self.misspelt_use((path, i), self.names_of(m), message, help, span);
            return None;
        }

        Some(t)
    }

    /// What a package shows to others is written in interfaces: `lib.nzi` alone
    /// doesn't say what an `Order` can do.
    fn shows(&mut self, target: &Target, name: &str, span: &Span) {
        let home = |m: &usize| match target {
            Target::Module(shown) => m == shown,
            Target::Item(full, _) => {
                self.modules[*m].declared.contains_key(name) && self.modules[*m].full(name) == *full
            }
            Target::RustModule(_) => false,
        };
        let Some(m) = (0..self.modules.len()).find(home) else { return };
        let module = &self.modules[m];

        if module.std() || module.interface.is_some() {
            return;
        }

        let file = snake(short_name(&module.name));
        let message = format!("other packages can't use `{name}`: there is no `{file}.nzi` that lists it");
        let help = format!("`nozomi interface --write` makes it from `{file}.nz`");
        self.error("private", span, message, Some(help));
    }

    /// The place whose names `use Crate.Order.*` takes.
    fn place(&mut self, path: &[String], span: &Span) -> Option<Place> {
        match path {
            [first] if first == "Crate" => return Some(Place::Module(self.root())),
            [first] if first == "Nozomi" => return Some(Place::Library),
            [first] if first == "Rust" => {
                let help = "write `use Rust.regex.*` for what is in the crate `regex`".to_string();
                self.error("unknown-name", span, "`*` takes the names of one crate".into(), Some(help));
                return None;
            }
            [first] => {
                if let Some(m) = self.package(first, span) {
                    return Some(Place::Module(m));
                }
            }
            [first, name] if first == "Nozomi" => {
                if let Some(m) = self.std(name) {
                    return Some(Place::Module(m));
                }
            }
            [first, names @ ..] if first == "Rust" => {
                return match self.importer(names.first()?)?.module(names, span) {
                    Ok(module) => Some(Place::Rust(module)),
                    Err(problem) => {
                        self.rust_error(span, problem);
                        None
                    }
                };
            }
            _ => {}
        }

        match self.used(path, span)? {
            Target::Module(m) => Some(Place::Module(m)),
            Target::Item(..) | Target::RustModule(_) => {
                let message = format!("`{}` isn't a module, so `*` has nothing to take", path.join("."));
                let help = format!("use it by its name: `use {}`", path.join("."));
                self.error("unknown-name", span, message, Some(help));
                None
            }
        }
    }

    fn use_star(&mut self, path: &[String], span: &Span) {
        let Some(from) = self.place(path, span) else {
            return self.leave_out(&[path, &[EVERYTHING.to_string()]].concat());
        };

        if let Place::Module(m) = from {
            let start = self.modules[m].range.start;
            self.use_targets.push((span.clone(), UseTarget::Module(start..start)));
        }

        // Methods of the traits in a Rust module work after it.
        let is_used = matches!(from, Place::Rust(_));
        self.stars.push(Star { path: path.join("."), from, span: span.clone(), is_used });
    }

    /// `removed` is the text that goes if nothing uses the name.
    fn use_line(&mut self, path: &[String], span: &Span, removed: Span) {
        if let [path @ .., last] = path {
            if last == EVERYTHING {
                return self.use_star(path, span);
            }
        }

        let errors = self.errors.len();
        let Some(target) = self.used(path, span) else {
            if self.errors.get(errors).is_some_and(|e| e.code == "unknown-name") {
                self.moved_use(path, span, removed);
            }

            return self.leave_out(path);
        };
        let last = path.last().expect("a name");
        let interface = self.modules[self.at].interface.as_ref();
        let is_shown = self.is_root(self.at) && interface.is_some_and(|l| l.range.contains(&span.start));

        if is_shown {
            self.shows(&target, last, span);
        }

        if self.modules[self.at].declared.contains_key(last) {
            return self.error("duplicate-name", span, format!("this file already has its own `{last}`"), None);
        }

        // Methods of a Rust trait work after a `use` of it.
        let can_be_unused = path[0] != "Rust" || matches!(target, Target::RustModule(_));

        if can_be_unused && !is_shown {
            self.unused.entry(last.clone()).or_default().push((span.clone(), removed));
        }

        self.use_targets.push((span.clone(), self.use_target(&target)));
        self.uses.insert(last.clone(), target);
    }

    fn removable_use(&mut self, span: &Span, removed: Span, message: String) {
        let mut w = CheckError::new("unused-use", span, message);
        let is_line = removed.start == span.start && self.sources.text(span).starts_with("use ");
        w.help = Some(if is_line { "remove this line" } else { "remove it from this line" }.into());
        w.fix = Fix::replace(Applies::Machine, removed, "");
        self.warnings.push(w);
    }

    /// An editor can go to the module of `use Crate.Order.{open, close}`.
    fn group_target(&mut self, path: &[String], line: &Span) {
        let text = self.sources.text(line);
        let length = text.split('{').next().unwrap_or_default().trim_end_matches(['.', ' ']).len();
        let span = line.start..line.start + length;

        if path[0] != "Rust" && self.errors.is_empty() {
            if let Some(Place::Module(m)) = self.place(path, &span) {
                let start = self.modules[m].range.start;
                self.use_targets.push((span, UseTarget::Module(start..start)));
            }
        }
    }

    fn use_target(&self, target: &Target) -> UseTarget {
        match target {
            Target::Module(m) => {
                let start = self.modules[*m].range.start;
                UseTarget::Module(start..start)
            }
            Target::Item(full, _) => UseTarget::Item(full.clone()),
            Target::RustModule(names) => UseTarget::RustModule(format!("Rust.{}", names.join("."))),
        }
    }

    // ------------------------------------------------------------- the walk

    fn resolve_module(&mut self, at: usize) {
        self.at = at;
        self.uses.clear();
        self.stars.clear();
        self.locals.clear();
        let mut items = std::mem::take(&mut self.modules[at].items);
        self.use_lines(at);

        for item in &mut items {
            self.item(item);
        }

        // With those that a `*` gave, which are known now.
        let scope_uses = self.uses.iter().map(|(name, target)| (name.clone(), self.use_target(target))).collect();
        let scope_mods = self.modules[at]
            .mods
            .iter()
            .map(|(k, m)| {
                let start = self.modules[*m].range.start;
                (k.clone(), start..start)
            })
            .collect();
        self.module_scopes.push(ModuleScope {
            name: self.modules[at].name.clone(),
            range: self.modules[at].range.clone(),
            interface_range: self.modules[at].interface.as_ref().map(|i| i.range.clone()),
            uses: scope_uses,
            mods: scope_mods,
        });
        let module = &self.modules[at];
        let own = module.declared.iter().map(|(name, item)| (name, module.full(name), *item));
        let used = self.uses.iter().filter_map(|(name, target)| match target {
            Target::Item(full, item) => Some((name, full.clone(), *item)),
            Target::Module(m) => match self.main_type(*m) {
                Some(Target::Item(full, item)) => Some((name, full, item)),
                _ => None,
            },
            Target::RustModule(_) => None,
        });
        let types = own.chain(used).filter(|(.., item)| matches!(item, Item::Struct | Item::Type));
        // A Rust type can be imported under more than one name.
        let mut names = HashMap::new();
        for (name, full, _) in types {
            let best = names.entry(full).or_insert_with(|| name.clone());
            if name < best {
                best.clone_from(name);
            }
        }
        self.names.0.push((module.range.clone(), names));

        let unused = std::mem::take(&mut self.unused).into_iter();
        // A module and its interface can both have the line.
        let unused = unused.flat_map(|(name, lines)| lines.into_iter().map(move |line| (name.clone(), line)));
        let stars = std::mem::take(&mut self.stars).into_iter().filter(|s| !s.is_used);
        let stars = stars.map(|s| (format!("{}.*", s.path), (s.span.clone(), self.sources.line_of(&s.span))));

        let unused: Vec<_> = unused.chain(stars).collect();

        for (name, (span, removed)) in &unused {
            self.removable_use(span, removed.clone(), format!("nothing uses `{name}`"));

            if let Some((braces, kept)) = self.only_other(at, span, &unused) {
                self.warnings.last_mut().expect("just added").fix = Fix::replace(Applies::Machine, braces, &kept);
            }
        }

        items.retain(|i| !matches!(i, Stmt::Use { .. } | Stmt::Mod { .. }));
        self.modules[at].items = items;
    }

    /// The braces of `use Crate.{Order, open}`, and the name that stays without them.
    fn only_other(&self, module: usize, unused: &Span, all: &[(String, (Span, Span))]) -> Option<(Span, String)> {
        let lines = &self.modules[module].use_lines;
        let (names, line) = lines.iter().find(|(names, _)| names.iter().any(|n| n.span == *unused))?;
        let [a, b] = &names[..] else { return None };
        let kept = if a.span == *unused { &b.span } else { &a.span };
        let text = self.sources.text(line);
        let braces = text.find('{')?..text.rfind('}')? + 1;
        let is_plain =
            !crate::fix::has_comment(&text[braces.clone()]) && !all.iter().any(|(_, (span, _))| span == kept);
        let braces = line.start + braces.start..line.start + braces.end;
        is_plain.then(|| (braces, self.sources.text(kept).to_string()))
    }

    fn use_lines(&mut self, module: usize) {
        let mut before: HashSet<(Vec<String>, String)> = HashSet::new();

        for (names, line) in self.modules[module].use_lines.clone() {
            for (i, UsedName { path, span }) in names.iter().enumerate() {
                let removed = match (names.get(i + 1), i.checked_sub(1)) {
                    (Some(next), _) => span.start..next.span.start,
                    (None, Some(before)) => names[before].span.end..span.end,
                    (None, None) => self.sources.line_of(&line),
                };
                // A module and its interface can both have the line.
                let file = self.sources.locate(span).0.to_string();

                if !before.insert((path.clone(), file)) {
                    // The walk over the module itself says so, and not one for the meaning of a type in it.
                    if self.inside_aliases.is_empty() {
                        let message = format!("this file already has the `use` of `{}`", path.join("."));
                        self.removable_use(span, removed, message);
                    }

                    continue;
                }

                self.use_line(path, span, removed);
            }

            if let [UsedName { path, .. }, _, ..] = &names[..] {
                self.group_target(&path[..path.len() - 1], &line);
            }
        }
    }

    fn item(&mut self, s: &mut Stmt) {
        let at = self.at;

        match s {
            Stmt::Fns { fns, .. } => {
                for f in fns {
                    self.is_in_example = self.examples.contains(&f.span.start);
                    self.function(f, &[]);
                    self.is_in_example = false;
                    f.name = self.modules[at].full(&f.name);
                }
            }
            Stmt::Struct(d) => {
                d.fields.iter_mut().for_each(|f| self.ty(&mut f.1, &d.generics, &d.span));
                d.name = self.modules[at].full(&d.name);
                self.whole_derives(&mut d.deriving, &d.span);
                self.rust_derives(&d.name, &d.deriving, !d.generics.is_empty(), &d.span, &d.attributes);
            }
            Stmt::Enum(d) => {
                for v in &mut d.variants {
                    match &mut v.payload {
                        VariantPayload::None => {}
                        VariantPayload::Tuple(ts) => ts.iter_mut().for_each(|t| self.ty(t, &d.generics, &d.span)),
                        VariantPayload::Record(fs) => {
                            fs.iter_mut().for_each(|f| self.ty(&mut f.1, &d.generics, &d.span))
                        }
                    }
                }

                d.name = self.modules[at].full(&d.name);
                self.whole_derives(&mut d.deriving, &d.span);
                self.rust_derives(&d.name, &d.deriving, !d.generics.is_empty(), &d.span, &d.attributes);
            }
            Stmt::Trait(d) => {
                let span = d.span.clone();
                self.traits(&mut d.supers, &span);
                self.no_fields_of_self(&d.items);
                self.only_members("trait", &d.items);
                d.items.iter_mut().for_each(|i| self.member_item(i, &[]));
                d.name = self.modules[at].full(&d.name);
            }
            Stmt::Impl(d) => {
                name_option(&mut d.ty);
                let mut generics: Vec<String> = d.bounds.iter().map(|b| b.param.clone()).collect();

                // `impl Stack<T>` names the parameter without a list.
                if let Type::Path { args, .. } = &d.ty {
                    for a in args {
                        if let Type::Path { segments, args } = a {
                            if args.is_empty() && segments.len() == 1 && segments[0].len() == 1 {
                                generics.push(segments[0].clone());
                            }
                        }
                    }
                }

                let short = crate::ast::type_last_name(&d.ty).unwrap_or_default();
                let shown = if short.is_empty() { crate::print::ty(&d.ty) } else { short.clone() };

                if self.aliases.contains_key(&self.modules[at].full(&short)) {
                    self.error(
                        "foreign-impl",
                        &d.span,
                        format!("`{short}` is only another name for a type, so it can't have its own methods"),
                        Some(format!("make it a type of its own: `type {short} = distinct …`")),
                    );
                }

                if d.trait_name.is_none() && !self.modules[at].std() && !self.modules[at].declared.contains_key(&short)
                {
                    self.error(
                        "foreign-impl",
                        &d.span,
                        format!("`{shown}` isn't declared in this file, so it can't get methods here"),
                        Some("write a function that takes it, and call it in a pipe: `x |> f`".into()),
                    );
                }

                if let Type::Dyn(name) = &d.ty {
                    let message = format!("`dyn {name}` can't have an `impl` of its own");
                    let help = Some("write the method in the trait, with a body".into());
                    self.error("unsupported", &d.span, message, help);
                }

                self.ty(&mut d.ty, &generics, &d.span);
                name_option(&mut d.ty);

                if let Some(t) = &mut d.trait_name {
                    self.is_impl = true;
                    self.ty(t, &generics, &d.span);
                    self.is_impl = false;
                }

                self.rust_impl(d);

                self.bounds(&mut d.bounds, &generics, &d.span);
                self.only_members(if d.trait_name.is_some() { "impl of a trait" } else { "impl" }, &d.items);
                d.items.iter_mut().for_each(|i| self.member_item(i, &generics));
            }
            Stmt::Const { name, ty, value, span } => {
                if let Some(t) = ty {
                    self.ty(t, &[], span);
                }

                self.expr(value);
                *name = self.modules[at].full(name);
            }
            Stmt::Val(v) => {
                self.val(v, &[]);
                v.name = self.modules[at].full(&v.name);
            }
            Stmt::Type(t) => {
                if let Some(ty) = &mut t.ty {
                    self.ty(ty, &t.generics, &t.span);
                } else {
                    let help = Some("write what it stands for, as in `type Row = Vector<u32>`".into());
                    self.error("syntax", &t.span, format!("`type {}` needs a type", t.name), help);
                }

                t.name = self.modules[at].full(&t.name);
            }
            Stmt::Decl { kind: "val", span } => self.unread_val(span),
            Stmt::Mod { .. } | Stmt::Use { .. } | Stmt::Decl { .. } | Stmt::Extern(_) => {}
            other => {
                if at != 0 {
                    let span = stmt_span(other);
                    let edit = as_const(other);
                    let or_const = if edit.is_some() { ", or make it a `const`" } else { "" };
                    let before = self.errors.len();
                    self.error(
                        "statement-in-module",
                        &span,
                        "a module holds only declarations; statements run in the main file".into(),
                        Some(format!("put it in a function{or_const}")),
                    );

                    if let Some(e) = self.errors.get_mut(before) {
                        e.fix = edit.map(|edit| Fix { applies: Applies::Maybe, edits: vec![edit] });
                    }
                }

                if self.locals.is_empty() {
                    self.locals.push(HashSet::new());
                }

                self.stmt(other);
            }
        }
    }

    /// An error for each line of an `impl` or a `trait` that nothing would read.
    fn only_members(&mut self, place: &str, items: &[Stmt]) {
        let (block, holds) = match place {
            "trait" => ("trait", "a trait has only `val` lines, functions and `type` lines"),
            _ => ("impl", "an `impl` has only functions"),
        };

        for item in items {
            let (message, help) = match item {
                // What can't be read has its error already, or gets one.
                Stmt::Fns { .. } | Stmt::Decl { .. } => continue,
                Stmt::Val(_) if block == "trait" => continue,
                Stmt::Type(_) if place != "impl" => continue,
                Stmt::Val(v) => {
                    let takes = match v.receiver {
                        Some(Receiver::Ref) => "&self",
                        Some(Receiver::RefMut) => "&mut self",
                        Some(Receiver::Value) => "self",
                        None => "…",
                    };
                    let (name, gives) = (&v.name, crate::print::ty(&v.ret));
                    let help = format!("write the types in its `let` line: `let {name} {takes} : {gives} = …`");
                    ("a `val` line goes in a trait or an interface".to_string(), help)
                }
                Stmt::Type(_) => {
                    let help =
                        "move it to the top of the file: only the `impl` of a trait can say what a type of it is";
                    ("a `type` line goes at the top level of the file".into(), help.to_string())
                }
                Stmt::Const { name, .. } => {
                    let help = format!("move it out of the `{block}`, to the top of the file: then it is `{name}`");
                    ("a constant goes at the top level of the file".into(), help)
                }
                Stmt::Struct(_)
                | Stmt::Enum(_)
                | Stmt::Trait(_)
                | Stmt::Impl(_)
                | Stmt::Extern(_)
                | Stmt::Use { .. }
                | Stmt::Mod { .. } => (holds.into(), format!("move this out of the `{block}`, to the top of the file")),
                Stmt::Let { .. }
                | Stmt::Assign { .. }
                | Stmt::For { .. }
                | Stmt::While { .. }
                | Stmt::Return { .. }
                | Stmt::Continue { .. }
                | Stmt::Break { .. }
                | Stmt::Fail { .. }
                | Stmt::Expr(_) => (holds.into(), "put this in one of its functions".into()),
            };
            self.error("syntax", &crate::lint::span_of(item), message, Some(help));
        }
    }

    /// An item of an `impl` or a `trait`: it keeps its name.
    fn member_item(&mut self, s: &mut Stmt, generics: &[String]) {
        match s {
            Stmt::Fns { fns, .. } => fns.iter_mut().for_each(|f| self.function(f, generics)),
            Stmt::Val(v) => self.val(v, generics),
            Stmt::Type(t) => {
                self.traits(&mut t.bounds, &t.span);

                if let Some(ty) = &mut t.ty {
                    self.ty(ty, generics, &t.span);
                }
            }
            Stmt::Decl { kind: "val", span } => self.unread_val(span),
            Stmt::Decl { kind: "attribute", span } => self.attribute(span, false),
            _ => {}
        }
    }

    fn val(&mut self, v: &mut ValDef, generics: &[String]) {
        let mut all = generics.to_vec();
        all.extend(v.bounds.iter().map(|b| b.param.clone()));
        self.bounds(&mut v.bounds, &all, &v.span);

        for p in &mut v.params {
            self.ty(&mut p.ty, &all, &v.span);

            if let Some(d) = &mut p.default {
                self.expr(d);
            }
        }

        self.ty(&mut v.ret, &all, &v.span);
    }

    fn bounds(&mut self, bounds: &mut [Bound], generics: &[String], span: &Span) {
        for b in bounds {
            self.traits(&mut b.traits, span);
            b.items.iter_mut().for_each(|i| self.ty(&mut i.1, generics, span));
        }
    }

    fn traits(&mut self, traits: &mut [String], span: &Span) {
        for t in traits {
            *t = t.strip_prefix("Std.").unwrap_or(t).to_string();
            let names: Vec<String> = t.split('.').map(String::from).collect();
            let names: Vec<&str> = names.iter().map(|n| n.as_str()).collect();

            // Nothing is in a trait: `Store.Key` is none.
            if let Some((Target::Item(full, _), _)) = self.path(&names, span).filter(|(_, used)| *used == names.len()) {
                *t = full;

                if let Some(rust) = self.rust.as_mut().filter(|_| t.starts_with("Rust.")) {
                    rust.trait_bound(t);
                }
            }
        }
    }

    fn function(&mut self, f: &mut FnDef, generics: &[String]) {
        let mut all = generics.to_vec();
        all.extend(f.generics.iter().cloned());
        let around = self.type_params.len();
        self.type_params.extend(all.iter().cloned());
        self.bounds(&mut f.bounds, &all, &f.span);
        self.locals.push(HashSet::new());

        if f.receiver.is_some() {
            self.locals.last_mut().unwrap().insert("self".into());
        }

        for p in &mut f.params {
            if let Some(t) = &mut p.ty {
                self.ty(t, &all, &p.pat.span);
            }

            if let Some(d) = &mut p.default {
                self.expr(d);
            }

            self.pat(&mut p.pat);
        }

        if let Some(t) = &mut f.ret {
            self.ty(t, &all, &f.span);
        }

        self.expr(&mut f.body);
        self.locals.pop();
        self.type_params.truncate(around);
    }

    fn ty(&mut self, t: &mut Type, generics: &[String], span: &Span) {
        self.names_in(t, generics, span);

        if let Some(text) = text_outside(t, false, false) {
            self.rust_error(span, only_in_brackets(&text));
        }
    }

    fn names_in(&mut self, t: &mut Type, generics: &[String], span: &Span) {
        match t {
            Type::Path { segments, args } if segments[..] == ["Box"] && matches!(args[..], [Type::Dyn(_)]) => {
                let Type::Dyn(name) = &mut args[0] else { unreachable!("just seen") };
                self.traits(std::slice::from_mut(name), span);

                if name.starts_with("Rust.") {
                    let name = name.clone();
                    *t = self.rust_object(&name, true, span);
                }
            }
            Type::Path { .. } => self.path_type(t, None, generics, span),
            Type::Ref { mutable, inner } if matches!(**inner, Type::Path { .. }) => {
                self.path_type(inner, Some(*mutable), generics, span)
            }
            Type::Ref { inner, .. } | Type::Ptr { inner, .. } | Type::Slice(inner) | Type::Option(inner) => {
                self.names_in(inner, generics, span)
            }
            Type::Dyn(name) => {
                self.traits(std::slice::from_mut(name), span);

                if name.starts_with("Rust.") {
                    let name = name.clone();
                    *t = self.rust_object(&name, false, span);
                    return;
                }

                if !self.dyns.iter().any(|d| d.0 == *name) {
                    self.dyns.push((name.clone(), span.clone()));
                }
            }
            Type::Array { elem, len } => {
                self.names_in(elem, generics, span);

                if let Some(l) = len {
                    self.expr(l);
                }
            }
            Type::Tuple(ts) => ts.iter_mut().for_each(|t| self.names_in(t, generics, span)),
            Type::Fn { params, ret } => {
                params.iter_mut().for_each(|t| self.names_in(t, generics, span));
                self.names_in(ret, generics, span);
            }
            Type::Infer => {}
        }
    }

    /// The type of a `dyn` of this trait, or of a `Box` with one.
    fn rust_object(&mut self, name: &str, is_boxed: bool, span: &Span) -> Type {
        match self.importer(crate_of(name)).map(|rust| rust.dyn_named(name, is_boxed)) {
            Some(Ok(object)) => Type::Path { segments: vec![object], args: vec![] },
            Some(Err(problem)) => {
                self.rust_error(span, problem);
                Type::Infer
            }
            None => Type::Infer,
        }
    }

    /// The type `Map<String, u32>`, or a `&Map<String, u32>` that `is_mut` or not.
    fn path_type(&mut self, t: &mut Type, is_mut: Option<bool>, generics: &[String], span: &Span) {
        let Type::Path { segments, args } = t else { return };
        args.iter_mut().for_each(|a| self.names_in(a, generics, span));
        let written = segments.join(".");
        self.in_type = Some(written.clone());
        self.named_type(t, generics, span);

        let full = if let Type::Path { segments, .. } = t { segments[0].clone() } else { String::new() };

        if !self.is_impl && self.names_trait(&full) {
            self.trait_as_type(&full, &written, is_mut, span);
            *t = Type::Infer;
        }

        self.in_type = None;

        // An own `Option` has another full name.
        if let Type::Path { segments, args } = t {
            if *segments == ["Option"] && args.len() == 1 {
                *t = Type::Option(Box::new(args.remove(0)));
            }
        }
    }

    fn names_trait(&self, full: &str) -> bool {
        match full.starts_with("Rust.") {
            true => self.rust.as_ref().is_some_and(|rust| rust.has_trait(full)),
            false => self.is_trait(full),
        }
    }

    /// `c: &mut Count`, where `Count` is a trait.
    fn trait_as_type(&mut self, full: &str, name: &str, is_mut: Option<bool>, span: &Span) {
        let rust = self.rust.as_mut().filter(|_| full.starts_with("Rust."));
        let refused = rust.and_then(|rust| rust.dyn_named(full, false).err());
        let can_fix = refused.is_none() && is_mut.is_some();
        let help = refused.map(|(why, _)| why).unwrap_or_else(|| match is_mut {
            Some(true) => format!("write `&mut dyn {name}`"),
            Some(false) => format!("write `&dyn {name}`"),
            None => format!("borrow it, as in `&dyn {name}`"),
        });
        let before = self.errors.len();
        self.error("type-mismatch", span, format!("`{name}` is a trait, not a type"), Some(help));

        if let Some(e) = self.errors.get_mut(before).filter(|_| can_fix) {
            e.fix = Fix::replace(Applies::Machine, span.clone(), format!("dyn {name}"));
        }
    }

    /// The type `Map<String, u32>`, whose arguments are done.
    fn named_type(&mut self, t: &mut Type, generics: &[String], span: &Span) {
        let Type::Path { segments, args } = t else { return };

        // `T`, or `T.Item` of its trait.
        let is_param = generics.contains(&segments[0]) || self.type_params.contains(&segments[0]);

        if is_param || segments[0] == "Self" || is_number(&segments[0]) {
            return;
        }

        let names: Vec<String> = segments.clone();
        let names: Vec<&str> = names.iter().map(|s| s.as_str()).collect();

        match self.any_path(&names, span) {
            Some((Target::Item(full, Item::Struct | Item::Type), used)) => {
                let is_str = |t: &Type| matches!(t, Type::Path { segments, .. } if segments[0] == "str");

                if full == "Rust.std.borrow.Cow" && matches!(args.as_slice(), [t] if is_str(t)) {
                    args.clear();
                    *segments = vec![COW.into()];
                    return;
                }

                // `IResult<&str, u32, Error<&str>>`, whose last type is there if nobody writes one.
                if let Some((names, mut meant)) = self.open_meaning(&full, args.len()).or_else(|| self.meaning(&full)) {
                    if names.len() == args.len() {
                        type_names::fill_in(&mut meant, &names, args);
                    } else {
                        let count = if names.len() == 1 { "a type" } else { &format!("{} types", names.len()) };
                        let message = format!("`{}` needs {count}, but has {}", short_name(&full), args.len());
                        self.error("type-mismatch", span, message, None);
                    }

                    *t = meant;
                    return;
                }

                if let Some(rust) = &mut self.rust {
                    rust.add_defaults(&full, args);
                }

                let all = self.rust.as_mut().and_then(|rust| rust.with_all_types(&full, args));
                let full = if full == RUST_DURATION { self.duration() } else { full };
                segments.splice(..used, [full]);

                match all {
                    Some(Ok((name, own))) => (*segments, *args) = (vec![name], own),
                    Some(Err(problem)) => self.rust_error(span, problem),
                    None => {}
                }
            }
            Some((Target::Module(m), _)) => {
                let name = self.modules[m].name.clone();
                self.error("type-mismatch", span, format!("`{name}` is a module, not a type"), None);
            }
            Some((Target::RustModule(_), _)) => {
                self.error("type-mismatch", span, format!("`{}` is a module, not a type", names.join(".")), None);
            }
            Some((Target::Item(_, Item::Value), _)) => {}
            None => self.note_unknown_type(&names, generics, span),
        }
    }

    /// `let crc: Crc<u16> = Crc.new …`: what is written here says whose `new` is meant.
    fn make_as_written(&mut self, ty: &Type, value: &mut Expr) {
        let (Type::Path { segments, .. }, Some((of, span))) = (ty, made_by(value)) else { return };
        let Some(rust) = &self.rust else { return };
        let full = &segments[0];

        if rust.is_another_kind(full, of) {
            of.clone_from(full);
        }

        if of == full && full.starts_with("Rust.") && !self.aliased.contains_key(span) {
            let meant = Aliased { params: vec![], ty: ty.clone(), open: None, is_guess: true };
            self.aliased.insert(span.clone(), meant);
        }
    }

    fn scope(&mut self, f: impl FnOnce(&mut Self)) {
        self.locals.push(HashSet::new());
        f(self);
        self.locals.pop();
    }
    fn bind(&mut self, name: &str) {
        if let Some(s) = self.locals.last_mut() {
            s.insert(name.to_string());
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        let guard = |l: &mut Self, g: &mut Option<Expr>| {
            if let Some(g) = g {
                l.expr(g);
            }
        };

        match s {
            Stmt::Let { pat, ty, value, else_, .. } => {
                if let Some(t) = ty {
                    self.ty(t, &[], &pat.span);
                }

                self.expr(value);

                if let Some(ty @ Type::Path { .. }) = ty {
                    self.make_as_written(ty, value);
                }

                if let Some(e) = else_ {
                    self.expr(e);
                }

                self.pat(pat);
            }
            Stmt::Fns { fns, .. } => {
                fns.iter().for_each(|f| self.bind(&f.name));
                fns.iter_mut().for_each(|f| self.function(f, &[]));
            }
            Stmt::Const { name, ty, value, span } => {
                if let Some(t) = ty {
                    self.ty(t, &[], span);
                }

                self.expr(value);
                self.bind(name);
            }
            Stmt::Assign { target, op, value, .. } => {
                if let Some(op) = op {
                    self.members.extend([op.text().to_string(), format!("{}=", op.text())]);
                }

                if let ExprKind::Index(..) = &target.kind {
                    self.members.insert(INDEX_MUT.to_string());
                }

                self.expr(target);
                self.expr(value);
            }
            Stmt::For { pat, iter, body, .. } => {
                self.expr(iter);
                self.scope(|l| {
                    l.pat(pat);
                    l.expr(body);
                });
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond);
                self.expr(body);
            }
            Stmt::Return { value, guard: g, .. } => {
                if let Some(v) = value {
                    self.expr(v);
                }

                guard(self, g);
            }
            Stmt::Continue { guard: g, .. } | Stmt::Break { guard: g, .. } => guard(self, g),
            Stmt::Fail { value, guard: g, .. } => {
                self.members.insert("msg".into());
                self.expr(value);
                guard(self, g);
            }
            Stmt::Expr(e) => self.expr(e),
            Stmt::Struct(StructDef { span, .. })
            | Stmt::Enum(EnumDef { span, .. })
            | Stmt::Impl(ImplDef { span, .. })
            | Stmt::Trait(TraitDef { span, .. })
            | Stmt::Type(TypeItem { span, .. }) => {
                let help = Some("move it out of the function".into());
                self.error("syntax", span, "a type or trait goes at the top level of the file".into(), help);
            }
            Stmt::Decl { kind: "attribute", span } => self.attribute(span, false),
            Stmt::Decl { kind: "val", span } | Stmt::Val(ValDef { span, .. }) => {
                let help = "write the type at the name, as in `let n: u32 = 1` or `let twice (n: u32) : u32 = n * 2`";
                self.error("syntax", span, "a `val` line goes at the top level of the file".into(), Some(help.into()));
            }
            Stmt::Decl { .. } => {}
            Stmt::Extern(ExternDef { span, .. }) => {
                let help = Some("move it out of the function".into());
                self.error("syntax", span, "an `extern` block goes at the top level of the file".into(), help);
            }
            Stmt::Use { span, .. } | Stmt::Mod { span, .. } => {
                let span = span.clone();
                self.error(
                    "syntax",
                    &span,
                    "`use` and `mod` go at the top of the file, not in a function".into(),
                    None,
                );
            }
        }
    }

    /// The names it binds go to the innermost scope.
    fn pat(&mut self, p: &mut Pat) {
        match &mut p.kind {
            PatKind::Wild | PatKind::Unit => {}
            PatKind::Bind { name, .. } => self.bind(name),
            PatKind::Lit(e) => self.expr(e),
            PatKind::Range { start, end, .. } => {
                self.expr(start);
                self.expr(end);
            }
            PatKind::Tuple(ps) | PatKind::Or(ps) => ps.iter_mut().for_each(|p| self.pat(p)),
            PatKind::Variant { path, name, args, record } => {
                // A leading dot or a qualified case doesn't use an imported name.
                let is_bare = path.is_empty() && self.sources.text(&p.span).starts_with(name.as_str());

                if is_bare && is_case(name) {
                    self.global(name, &p.span);
                }

                self.path_of_case(path, name, &p.span);

                if !args.is_empty() && !self.sources.text(&p.span).starts_with('.') {
                    self.crate_struct(path, name, &p.span);
                }

                args.iter_mut().for_each(|p| self.pat(p));

                if let Some((fields, _)) = record {
                    if is_bare {
                        self.struct_name(name, &p.span);
                    }

                    fields.iter_mut().for_each(|(_, p)| self.pat(p));
                }
            }
            PatKind::Struct { name, fields, .. } => {
                self.struct_name(name, &p.span);
                fields.iter_mut().for_each(|(_, p)| self.pat(p));
            }
            PatKind::Slice { before, rest, after } => {
                before.iter_mut().chain(after).for_each(|p| self.pat(p));

                if let Some(Rest { name: Some(n), .. }) = rest {
                    self.bind(n);
                }
            }
            PatKind::As(p, name) => {
                self.pat(p);
                self.bind(name);
            }
        }
    }
    /// The whole name of the enum in `Job.Queued`, or of the struct in `Shapes.Point { x }`.
    fn path_of_case(&mut self, path: &mut Vec<String>, name: &mut String, span: &Span) {
        if path.is_empty() || path[0] == "Self" {
            return;
        }

        let names: Vec<&str> = path.iter().chain([&*name]).map(|n| n.as_str()).collect();
        let len = names.len();

        match self.path(&names, span) {
            Some((Target::Item(full, _), used)) if used == len => {
                *name = self.item_meaning(full);
                path.clear();
            }
            Some((Target::Item(full, _), used)) => {
                path.splice(..used, [self.item_meaning(full)]);
            }
            _ => {}
        }
    }

    /// `Reverse x` can be the struct `Reverse(x)` of a crate, unless the value has a variant
    /// `Reverse`: only the types know that.
    fn crate_struct(&mut self, path: &mut Vec<String>, name: &str, span: &Span) {
        if !path.is_empty() {
            return;
        }

        // After a path it's the whole name.
        let full = match name.starts_with("Rust.") {
            true => Some(name.to_string()),
            false => match self.global(name, span) {
                Some(Target::Item(full, Item::Struct)) => Some(self.item_meaning(full)),
                _ => None,
            },
        };

        if let Some(full) = full.filter(|n| n.starts_with("Rust.")) {
            *path = vec![full, String::new()];
        }
    }
    fn struct_name(&mut self, name: &mut String, span: &Span) {
        let target = match self.global(name, span) {
            None => return self.note_unknown_type(&[name], &[], span),
            Some(Target::Module(m)) => self.main_type(m),
            other => other,
        };

        if let Some(Target::Item(full, item)) = target {
            if item == Item::Struct || self.aliases.contains_key(&full) {
                *name = self.item_meaning(full);
            }
        }
    }

    fn block(&mut self, e: &mut Expr) {
        self.scope(|l| l.expr(e));
    }
    fn arms(&mut self, arms: &mut [Arm]) {
        for a in arms {
            self.scope(|l| {
                l.pat(&mut a.pat);

                if let Some(g) = &mut a.guard {
                    l.expr(g);
                }

                l.expr(&mut a.body);
            });
        }
    }
    fn parts(&mut self, parts: &mut [StrPart]) {
        for p in parts {
            if let StrPart::Hole { expr, .. } = p {
                self.expr(expr);
            }
        }
    }

    /// Is this `Process.exit`, or what the library has for it?
    fn is_exit(&self, f: &Expr) -> bool {
        match &f.kind {
            // A program with a `Process` of its own has this one as `Nozomi.Process`.
            ExprKind::Name(n) => n.strip_suffix(".exit").is_some_and(|of| {
                of.trim_start_matches("Nozomi.") == "Process" && self.modules.iter().any(|m| m.std() && m.name == of)
            }),
            ExprKind::Field(of, n) => n == "process_exit" && matches!(&of.kind, ExprKind::Name(n) if n == "Intrinsics"),
            _ => false,
        }
    }

    /// `A.B.c`, if `e` is a dotted path that starts at a name from outside
    /// the function.
    fn dotted(&self, e: &Expr) -> Option<Vec<String>> {
        match &e.kind {
            ExprKind::Name(n) if !self.is_local(n) => Some(vec![n.clone()]),
            ExprKind::Field(b, n) => {
                let mut v = self.dotted(b)?;
                v.push(n.clone());
                Some(v)
            }
            _ => None,
        }
    }

    /// `Math.sqrt x`, as other languages write it. The checker knows which number `x` is.
    fn is_method_of_math(&mut self, names: &[&str], span: &Span) -> bool {
        let ["Math", name] = names[..] else { return false };

        if self.own_modules.contains_key("Math") || !crate::check::is_written_as_method(name) {
            return false;
        }

        match self.global("Math", span) {
            Some(Target::Module(m)) => {
                self.loaded_std.get("Math") == Some(&m) && !self.modules[m].declared.contains_key(name)
            }
            Some(_) => false,
            None => true,
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        let member = match &e.kind {
            ExprKind::Field(_, name) => name,
            ExprKind::Binary(BinOp::Ne, ..) => EQ,
            ExprKind::Binary(op, ..) => op.text(),
            ExprKind::Index(..) => INDEX,
            ExprKind::Unary(UnOp::Neg, _) => NEG,
            ExprKind::Unary(UnOp::Not, _) => NOT,
            ExprKind::Try { label: None, .. } => FROM,
            _ => "",
        };

        if !member.is_empty() {
            self.members.insert(member.to_string());
        }

        // `parse` makes a Rust type with it.
        if matches!(&e.kind, ExprKind::Field(_, name) if name == "parse") {
            self.members.insert("from_str".into());
        }

        // The help for an `.into` names it.
        if member == "into" {
            self.members.insert("from".into());
        }

        // The help for a `.collect` where a list of a crate is wanted names it.
        if member == "collect" {
            self.members.insert("from_iter".into());
        }

        // So does the help for a text where the error of `anyhow` is wanted.
        if matches!(&e.kind, ExprKind::Name(n) | ExprKind::Variant(n) if n == "Err") {
            self.members.insert("msg".into());
        }

        self.has_long_some |= long_some(e).is_some();

        if let Some(names) = self.dotted(e) {
            let names: Vec<&str> = names.iter().map(|n| n.as_str()).collect();

            if self.is_method_of_math(&names, &e.span) {
                e.kind = ExprKind::Name(names.join("."));
                return;
            }

            // What isn't found here is the checker's to report.
            match self.path(&names, &e.span) {
                Some((Target::Item(full, _), used)) => {
                    let mut at = &mut *e;

                    for name in names[used..].iter().rev() {
                        self.members.insert(name.to_string());
                        let ExprKind::Field(b, _) = &mut at.kind else { unreachable!() };
                        at = b;
                    }

                    if let Some(t) = self.rust_meaning(&full) {
                        self.aliased.insert(at.span.clone(), t);
                    }

                    at.kind = ExprKind::Name(self.item_meaning(full));
                }
                Some((found @ (Target::Module(_) | Target::RustModule(_)), _)) => {
                    let name = match found {
                        Target::Module(m) => self.modules[m].name.clone(),
                        _ => names.join("."),
                    };
                    self.error(
                        "type-mismatch",
                        &e.span,
                        format!("`{name}` is a module, not a value"),
                        Some(format!("name something in it, as in `{name}.…`")),
                    );
                }
                None => self.members.extend(names[1..].iter().map(|n| n.to_string())),
            }

            return;
        }

        match &mut e.kind {
            ExprKind::Unit
            | ExprKind::Bool(_)
            | ExprKind::Int(..)
            | ExprKind::Float(..)
            | ExprKind::Char(_)
            | ExprKind::Bytes(_)
            | ExprKind::Name(_)
            | ExprKind::Variant(_)
            | ExprKind::End
            | ExprKind::Todo => {}
            ExprKind::Str(parts) => self.parts(parts),
            ExprKind::Tagged { tag, parts } => {
                if let Some(Target::Item(full, _)) = self.global(tag, &e.span) {
                    *tag = full;
                }

                self.parts(parts);
            }
            ExprKind::Field(b, _) => self.expr(b),
            ExprKind::Call(f, args) => {
                self.expr(f);
                args.iter_mut().for_each(|a| self.expr(&mut a.value));

                if let (true, [Arg { label: None, .. }]) = (self.is_exit(f), &args[..]) {
                    e.kind = ExprKind::Exit(Box::new(args.remove(0).value));
                }
            }
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Range { start, end, .. } => {
                self.expr(start);
                self.expr(end);
            }
            ExprKind::Unary(_, a)
            | ExprKind::Ref { expr: a, .. }
            | ExprKind::Move(a)
            | ExprKind::Dyn(a)
            | ExprKind::Unsafe(a)
            | ExprKind::Exit(a)
            | ExprKind::Await(a) => self.expr(a),
            ExprKind::Tuple(xs) | ExprKind::Array(xs) => xs.iter_mut().for_each(|x| self.expr(x)),
            ExprKind::Struct { name, fields } => {
                if !name[0].starts_with('.') && name[0] != "Self" {
                    let names: Vec<String> = name.clone();
                    let names: Vec<&str> = names.iter().map(|n| n.as_str()).collect();

                    match self.path(&names, &e.span) {
                        Some((Target::Item(full, _), used)) => drop(name.splice(..used, [self.item_meaning(full)])),
                        None if names.len() == 1 => self.note_unknown_type(&names, &[], &e.span),
                        _ => {}
                    }
                }

                // `Shape.Box { … }` is `.Box { … }` of that enum.
                if let [of, variant] = name.as_slice() {
                    *name = vec![format!(".{variant}"), of.clone()];
                }

                fields.iter_mut().for_each(|(_, x)| self.expr(x));
            }
            ExprKind::RecordUpdate { base, fields } => {
                self.expr(base);
                fields.iter_mut().for_each(|(_, x)| self.expr(x));
            }
            ExprKind::Closure { params, types, body, .. } => {
                for (p, t) in params.iter().zip(types) {
                    if let Some(t) = t {
                        self.ty(t, &[], &p.span);
                    }
                }

                self.scope(|l| {
                    params.iter_mut().for_each(|p| l.pat(p));
                    l.expr(body);
                });
            }
            ExprKind::Function(arms) => self.arms(arms),
            ExprKind::If { cond, then, else_ } => {
                self.expr(cond);
                self.block(then);

                if let Some(e) = else_ {
                    self.block(e);
                }
            }
            ExprKind::IfLet { pat, value, then, else_ } => {
                self.expr(value);
                self.scope(|l| {
                    l.pat(pat);
                    l.expr(then);
                });

                if let Some(e) = else_ {
                    self.block(e);
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                self.arms(arms);
            }
            ExprKind::Block(stmts) => self.scope(|l| stmts.iter_mut().for_each(|s| l.stmt(s))),
            ExprKind::Try { expr, label } => {
                self.expr(expr);

                match label {
                    Some(TryLabel::Context(e) | TryLabel::Error(e)) => self.expr(e),
                    Some(TryLabel::Variant { payload: Some(e), .. }) => self.expr(e),
                    _ => {}
                }
            }
        }
    }
}

pub(crate) fn stmt_span(s: &Stmt) -> Span {
    match s {
        Stmt::Let { span, .. }
        | Stmt::Assign { span, .. }
        | Stmt::For { span, .. }
        | Stmt::While { span, .. }
        | Stmt::Return { span, .. }
        | Stmt::Continue { span, .. }
        | Stmt::Break { span, .. }
        | Stmt::Fail { span, .. }
        | Stmt::Const { span, .. }
        | Stmt::Extern(ExternDef { span, .. })
        | Stmt::Decl { span, .. } => span.clone(),
        Stmt::Type(t) => t.span.clone(),
        Stmt::Val(v) => v.span.clone(),
        Stmt::Fns { fns, .. } => fns[0].span.clone(),
        Stmt::Expr(e) => e.span.clone(),
        _ => 0..0,
    }
}

/// `OrderItem` is in `order_item.nz`.
pub(crate) fn snake(name: &str) -> String {
    let mut out = String::new();

    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }

        out.extend(c.to_lowercase());
    }

    out
}

/// A name such as `Rust.std.path.PathBuf` that isn't in the brackets of a Rust type. Without
/// a `&`, the `String` of Rust is one of Nozomi there.
fn text_outside(t: &Type, is_inside: bool, is_lent: bool) -> Option<String> {
    let one = |t: &Type| text_outside(t, is_inside, false);

    match t {
        Type::Path { segments, args } => {
            let name = &segments[0];

            if let Some(text) = text_name(name) {
                let is_right = is_inside && (is_lent || !text.ends_with(".String"));
                return (!is_right).then(|| text.to_string());
            }

            let is_inside = is_inside || name.starts_with("Rust.");
            args.iter().find_map(|t| text_outside(t, is_inside, false))
        }
        Type::Ref { inner, .. } => text_outside(inner, is_inside, true),
        Type::Ptr { inner: t, .. } | Type::Slice(t) | Type::Option(t) | Type::Array { elem: t, .. } => one(t),
        Type::Tuple(ts) => ts.iter().find_map(one),
        Type::Fn { params, ret } => params.iter().chain([&**ret]).find_map(|t| text_outside(t, false, false)),
        Type::Dyn(_) | Type::Infer => None,
    }
}
fn only_in_brackets(text: &str) -> Problem {
    let (message, _) = has_own_type(text, "String");
    let help = "use `String`: calls of Rust convert it. The other name is only for the brackets of a Rust type";
    (message, Some(help.into()))
}

/// Does the language already have a type called this?
fn is_taken(name: &str) -> bool {
    crate::prelude::is_builtin_type(name)
        || matches!(name, "Box" | "Rc" | "Arc" | "Error" | "Range" | "Vec" | LAZY)
        || STD.iter().any(|s| s.0 == name)
}

fn is_case(name: &str) -> bool {
    matches!(name, "Some" | "None" | "Ok" | "Err")
}

/// A name of the language itself.
fn is_built_in(name: &str) -> bool {
    crate::prelude::is_builtin_type(name)
        || crate::prelude::is_prelude_fn(name)
        || crate::check::STD_TRAITS.contains(&name)
        || matches!(name, "Tasks" | "str" | "MutPtr" | "ConstPtr")
        || matches!(name, "Box" | "Rc" | "Arc" | "Error" | "Range" | "Ordering" | LAZY)
        || is_case(name)
}

/// The `val` line for a function as it is now. What it doesn't write itself is as in its old line, with
/// these `params` and this `ret`. `None` if that doesn't say it.
fn own_val(def: &FnDef, params: &[ValParam], ret: &Type) -> Option<String> {
    let mut parts = Vec::new();

    parts.extend(def.receiver.map(|receiver| match receiver {
        Receiver::Ref => "&self".to_string(),
        Receiver::RefMut => "&mut self".to_string(),
        Receiver::Value => "self".to_string(),
    }));

    if def.unit_param && def.params.is_empty() {
        parts.push("()".into());
    }

    let has_all = params.len() == def.params.len();

    for (i, p) in def.params.iter().enumerate() {
        let ty = p.ty.as_ref().or_else(|| params.get(i).filter(|_| has_all).map(|p| &p.ty))?;
        let ty = crate::print::ty(ty);
        parts.push(p.label.as_ref().map_or(ty.clone(), |label| format!("~{label}:{ty}")));

        if p.default.is_some() {
            return None;
        }
    }

    // A line for a function that was `async`.
    let was = match ret {
        Type::Path { segments, args } if segments == &[ASYNC] => &args[0],
        ret => ret,
    };
    let word = if def.is_async { "async " } else { "" };
    parts.push(format!("{word}{}", crate::print::ty(def.ret.as_ref().unwrap_or(was))));
    let is_unsafe = if def.is_unsafe { "unsafe " } else { "" };
    Some(format!("{is_unsafe}val {} : {}", def.name, parts.join(" -> ")))
}

/// A type's name, as the program writes it.
pub fn written_name(full: &str) -> &str {
    if let Some(own) = full.strip_prefix(OWN) {
        return own;
    }

    let has_no_module = STD_NAMES.iter().any(|(n, module)| full == format!("{module}.{n}"));

    if has_no_module {
        short_name(full)
    } else {
        full
    }
}

/// Where the `.` of a `Format.Text` is in an attribute, if it has one outside of its texts.
fn dot_in_path(attribute: &str) -> Option<usize> {
    let mut start = 0;

    for (i, part) in attribute.split('"').enumerate() {
        let is_path = |dot: usize| {
            let first = part[..dot].rsplit(|c: char| !c.is_alphanumeric() && c != '_').next();
            first.is_some_and(|name| name.starts_with(char::is_uppercase))
                && part[dot + 1..].starts_with(char::is_uppercase)
        };

        if let Some((dot, _)) = part.match_indices('.').find(|(dot, _)| i % 2 == 0 && is_path(*dot)) {
            return Some(start + dot);
        }

        start += part.len() + 1;
    }

    None
}

/// What the `use` lines of a file name: `Duration` is `Rust.chrono.Duration`.
type UsedNames = HashMap<String, String>;

/// A type with whole names, for a file and its interface. `of` is what `Self` stands for.
fn meant(t: &Type, of: &str, used: &UsedNames) -> String {
    let is_name = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let shown = crate::print::ty(t);

    let with_whole_name = |word: &str| {
        let first = word.split(|c| !is_name(c) || c == '.').next().unwrap_or_default();
        let whole = if first == "Self" { of } else { used.get(first).map_or(first, |path| path) };
        format!("{whole}{}", &word[first.len()..])
    };
    shown.split_inclusive(|c| !is_name(c)).map(with_whole_name).collect()
}

/// `Order.Status` is shown as `Status` when a value is printed.
pub fn short_name(full: &str) -> &str {
    full.rsplit('.').next().unwrap_or(full)
}

#[test]
fn the_library_keeps_its_names() {
    let mut linker = Linker::default();
    let main = linker.add("", "main.nz".into(), "", PathBuf::new(), Some(0), None);
    let module = &mut linker.modules[main];
    let functions = crate::prelude::PRELUDE.iter().map(|p| p.0);
    let traits = crate::check::STD_TRAITS.iter().copied();
    let numbers = crate::check::INTS.iter().chain(crate::check::FLOATS).copied();
    let types = "Vector Map String Atomic Ptr Intrinsics Task Io Option Result bool char Box Rc Arc
                 Error Range Ordering Tasks Some None Ok Err f32x8 boolx8 str MutPtr ConstPtr";

    for name in functions.chain(traits).chain(numbers).chain(types.split_whitespace()) {
        let kind = if crate::prelude::is_prelude_fn(name) { Item::Value } else { Item::Type };
        module.declared.insert(name.into(), kind);
        assert_ne!(module.full(name), name);
    }

    for (name, _) in library_names() {
        linker.modules[main].declared.insert(name.into(), Item::Type);
        if let Some(target) = linker.from_library(name, &(0..0)) {
            assert!(linker.inside(main, name) != Some(target), "{name}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_library_methods_are_as_the_parser_sees_them() {
        for (file, text) in STD_METHODS {
            let (parsed, errors) = nozomi_syntax::parser::parse_file(text);
            assert!(errors.is_empty(), "{file}");
            let impls = parsed.items.iter().filter_map(|s| if let Stmt::Impl(i) = s { Some(&i.items) } else { None });
            let fns = impls.flatten().filter_map(|s| if let Stmt::Fns { fns, .. } = s { Some(fns) } else { None });
            let names: Vec<&str> = fns.flatten().map(|f| f.name.as_str()).collect();
            assert!(!names.is_empty(), "{file}");
            assert_eq!(method_names(text).collect::<Vec<_>>(), names, "{file}");
        }
    }

    #[test]
    fn a_place_has_the_line_and_column_of_its_file() {
        let mut sources = Sources::default();
        let texts = ["let x = 1\n\nprint x\n", "", "\n\n", "print \"é\"\r\nprint 2", "é日\n\r\nü"];

        for (i, text) in texts.iter().enumerate() {
            let start = sources.add(format!("{i}.nz"), text);

            for at in 0..=text.len() {
                let found = sources.line_and_column(&(start + at..start + at));
                let column = at - text.as_bytes()[..at].iter().rposition(|b| *b == b'\n').map_or(0, |last| last + 1);
                let line = text.as_bytes()[..at].iter().filter(|b| **b == b'\n').count();
                assert_eq!(found, (&*format!("{i}.nz"), line + 1, column + 1), "{text:?} at {at}");

                if text.is_char_boundary(at) {
                    let place = crate::report::line_and_column(text, at);
                    assert_eq!(sources.position(start + at), place, "{text:?} at {at}");
                    assert_eq!(sources.line(start + at), text.lines().nth(line).unwrap_or(""), "{text:?} at {at}");
                }
            }
        }

        assert_eq!(sources.place(&(11..12)), "0.nz:3:1");
    }

    #[test]
    fn a_function_named_like_a_builtin_type_does_not_shadow_the_type() {
        let source = "\
let u32 (x: i64) : i64 = x + 1
let add (a: u32) (b: u32) : u32 = a + b
let main () = print \"#{u32 5}-#{add 1u32 2u32}\"
";
        let (errors, _) = crate::build::check("main.nz", source).unwrap_or_else(|_| panic!("check failed"));
        assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    }
}
