//! `nozomi build`: Nozomi source to a native program, through Rust.

use crate::ast::{Expr, ExprKind, File, FnDef, Pat, PatKind, Span, Stmt, StrPart, Test, TryLabel, Type};
use crate::check::{check_file_typed, check_for_editor, check_to_lower, CheckError, Facts, Ty, Typed};
use crate::core::{MethodFields, Program};
use crate::fix::slip::one_slip;
use crate::fix::tried;
pub use crate::fix::tried::Step;
use crate::fix::unsure::settle;
use crate::kept;
use crate::last_build::LastBuild;
use crate::link::{
    link_edited, link_for_build, link_with, link_with_core, link_with_open, Core, Linked, ModuleScope, Names, Sources,
    UseTarget, NOT_THERE,
};
use crate::must_build::{must_build_without, tries_inputs};
use crate::packages::ForBuild;
use crate::pieces::{Failed, Pieces};
use crate::program::{main_file_with, same_file};
use crate::release::{Lesson, Options, Release, SPACE};
use crate::runtime_crate;
use crate::rust::{in_source, print, print_apart, print_with_lines, translate_error, Division, File as RustFile};
use crate::rust_crates::{AlreadyRead, Crates, CratesFor, Libraries};
use crate::steps::step;
use crate::toolchain::{self, Needs, Rust};
use nozomi_syntax::table::{HashMap, HashSet, New};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// The name of the generated crate.
pub(crate) const CRATE: &str = "nozomi_program";

pub enum BuildError {
    /// Errors in the program.
    Program(Vec<CheckError>, Sources),
    /// Something outside it: no `rustc`, an unwritable file.
    Tool(String),
    /// The errors of a module's program are all in other files.
    Elsewhere(String),
}

/// The Rust source for a program, without compiling it.
pub fn to_rust(path: &str, source: &str) -> Result<crate::rust::Output, BuildError> {
    translate(path, source, CratesFor::Run).map(|t| print(&t.program, &t.sources, &HashSet::new()))
}

/// Every error in a program, without building it. For the file of a module,
/// the errors its program has in that file, or in its interface. A program
/// without errors can still have warnings.
pub fn check(path: &str, source: &str) -> Result<(Vec<CheckError>, Sources), BuildError> {
    checked(path, source).map(|t| (t.warnings, t.sources))
}

/// The program that a file belongs to, with what `ranges.rs` knew about its numbers.
pub(crate) fn with_notes(path: &str, source: &str) -> Result<Translated, BuildError> {
    let (main, text) = program_of(path, source)?;
    let lower = |file: &File, typed: Typed, crates: &Crates| {
        let mut program = crate::lower::lower_all(file, typed, crates)?;
        program.notes = Some(HashMap::new());
        Ok(program)
    };
    translate_with(&main, &text, &lower, false, None, CratesFor::Run)
}

/// Builds the program that a file belongs to as `nozomi build` does, to `out`, but with all line
/// numbers beside it.
pub(crate) fn build_to_read(
    path: &str,
    source: &str,
    work: &Path,
    out: &Path,
) -> Result<(Translated, crate::rust::Output), BuildError> {
    let (main, text) = program_of(path, source)?;
    let release = Release::default().for_program(Path::new(&main)).map_err(BuildError::Tool)?;
    let t = translate(&main, &text, release.crates())?;
    let print = |copied: &HashSet<Span>| print(&t.program, &t.sources, copied);
    let rust = compiled(&t, print, work, &Goal::ToRead(out, &release))?;
    Ok((t, rust))
}

/// The text of a file, with the type of everything it leaves without one.
pub fn types(path: &str, source: &str) -> Result<String, BuildError> {
    types_and_fields(path, source, (path, source)).map(|found| found.0)
}

fn types_and_fields(path: &str, source: &str, edited: (&str, &str)) -> Result<(String, MethodFields), BuildError> {
    let t = checked_with(path, source, edited)?;
    let name = |at: &Span, name: &str| t.names.of(at, name);
    let open = crate::check::open_types::open_types(&t.file, &t.program.borrows, &[], name);
    Ok((crate::annotate::annotate(path, source, &t.sources, &open), t.program.own_fields))
}

/// A draft of the `.nzi` for the file of a module, with `_` for each type that
/// its code leaves open.
pub fn interface(path: &str, source: &str) -> Result<String, BuildError> {
    let (typed, listed, fields) = typed_for_draft(path, source)?;
    Ok(crate::interface::draft(&typed, &listed, fields, &HashSet::new()))
}

/// The text of a module with its types, the interface it has, and which fields its methods list.
fn typed_for_draft(path: &str, source: &str) -> Result<(String, String, MethodFields), BuildError> {
    let own = Path::new(path).with_extension("nzi");
    let listed = std::fs::read_to_string(&own).unwrap_or_default();
    let own = own.to_string_lossy();
    // `nozomi interface order.nz > order.nzi` has made an empty one before this starts.
    let edited = if listed.trim().is_empty() { (&*own, NOT_THERE) } else { (path, source) };

    let (typed, fields) = match types_and_fields(path, source, edited) {
        Err(BuildError::Program(errors, _)) if errors.iter().all(is_open) => types_with_holes(path, source, edited)?,
        Err(BuildError::Elsewhere(_)) => types_with_holes(path, source, edited)?,
        other => other?,
    };

    Ok((typed, listed, fields))
}

/// Does nothing say what the type is?
fn is_open(e: &CheckError) -> bool {
    e.code == "annotation-needed"
}

/// What `nozomi interface --write` makes of a module: both of its files.
pub struct WithInterface {
    pub source: String,
    pub interface: String,
    /// The structs whose fields other modules use, so they stay public.
    pub open: Vec<String>,
}

/// Splits the file of a module that has no interface. The programs that have the module stay as
/// they are, or it is an error.
pub fn with_interface(path: &str, source: &str) -> Result<WithInterface, BuildError> {
    let (typed, listed, fields) = typed_for_draft(path, source)?;
    let own = Path::new(path).with_extension("nzi").to_string_lossy().into_owned();
    let hidden = crate::interface::hidden(source);
    let mut open = HashSet::new();
    let mut programs = Vec::new();

    for main in crate::program::main_files(Path::new(path)) {
        let text = std::fs::read_to_string(&main).map_err(|e| BuildError::Tool(format!("{}: {e}", main.display())))?;
        programs.push((main.to_string_lossy().into_owned(), text));
    }

    let all_seen = |new: &str, listed: &str| -> Vec<Seen> {
        let edited = [(path.to_string(), new.to_string()), (own.clone(), listed.to_string())];
        let alone = (path.to_string(), new.to_string());
        let programs = if programs.is_empty() { std::slice::from_ref(&alone) } else { &programs[..] };
        programs.iter().map(|(main, text)| see(main, text, &edited)).collect()
    };
    let before = all_seen(source, NOT_THERE);

    loop {
        let interface = crate::interface::draft(&typed, &listed, fields.clone(), &open);
        let without_types = functions_with_holes(&interface);

        if !without_types.is_empty() {
            return Err(BuildError::Tool(format!(
                "nothing says each type of {}: write them in `{path}`, and run this again",
                without_types.join(", ")
            )));
        }

        let new = crate::interface::without_listed(source, &open);
        let after = all_seen(&new, &interface);

        let new_errors = |(before, after): (&Seen, Seen)| after.without(before, path);
        let mut errors = before.iter().zip(after).map(new_errors).filter(|(errors, _)| !errors.is_empty());
        let Some((errors, sources)) = errors.next() else {
            let mut open: Vec<String> = open.into_iter().collect();
            open.sort();
            let layout = nozomi_syntax::format::format;
            let source = if layout(source) == source { layout(&new) } else { new };
            return Ok(WithInterface { source, interface: layout(&interface), open });
        };
        let more: Vec<&String> = hidden
            .iter()
            .filter(|name| !open.contains(*name))
            .filter(|name| errors.iter().any(|e| e.code == "private" && names_type(&e.message, name)))
            .collect();

        if more.is_empty() {
            return Err(BuildError::Program(errors, sources));
        }

        open.extend(more.into_iter().cloned());
    }
}

/// Does a message have `` `Order` `` or `` `Shop.Order` `` in it?
fn names_type(message: &str, name: &str) -> bool {
    message.split('`').skip(1).step_by(2).any(|shown| shown.rsplit('.').next() == Some(name))
}

/// The functions in a draft with a `_`, or a part of one, as they are shown to people.
fn functions_with_holes(interface: &str) -> Vec<String> {
    let has_hole = |line: &&str| {
        let ty = line.split_once(" : ").map_or("", |(_, ty)| ty);
        ty.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == "_")
    };
    let name = |line: &str| {
        let rest = line.split_once("val ")?.1;
        Some(format!("`{}`", rest.split([' ', '<']).next()?))
    };
    let lines = interface.lines().filter(|line| !line.trim_start().starts_with("//"));
    lines.filter(has_hole).filter_map(name).collect()
}

/// Every error of a program, also those that `check` only looks for when it has none of the
/// others.
struct Seen {
    errors: Vec<CheckError>,
    sources: Sources,
}

impl Seen {
    /// The errors that `before` doesn't have. If that has some, one of them can have hidden an
    /// error in another file than `path`, which nobody has made now.
    fn without(self, before: &Seen, path: &str) -> (Vec<CheckError>, Sources) {
        let mut known: Vec<(&str, &str)> = before.errors.iter().map(|e| (e.code, &*e.message)).collect();
        let was_good = known.is_empty();
        let module = |file: &str| Path::new(file).with_extension("nz").to_string_lossy().into_owned();
        let mut errors = self.errors;
        errors.retain(|e| {
            if let Some(at) = known.iter().position(|known| *known == (e.code, &*e.message)) {
                known.swap_remove(at);
                return false;
            }

            let is_here = || same_file(&module(self.sources.locate(&e.span).0), &module(path));
            was_good || e.code == "private" || is_here()
        });
        (errors, self.sources)
    }
}

/// The program, if it has no error about ownership either.
fn lowered_right(l: &Linked, typed: Typed, lower: &Lower) -> Result<Program, Vec<CheckError>> {
    let mut program = lower(&l.file, typed, &l.crates)?;
    crate::ownership::find_lending(&mut program, &l.file.library);
    let errors = crate::ownership::check(&mut program, &l.file.library);

    if errors.is_empty() {
        Ok(program)
    } else {
        Err(errors)
    }
}

fn see(main: &str, text: &str, edited: &[(String, String)]) -> Seen {
    let with = |core: Core| {
        let mut l = link_with(main, text, core, false, edited, CratesFor::Run, AlreadyRead::default());
        let mut errors = std::mem::take(&mut l.errors);
        let (found, _, typed, _) = check_to_lower(&l.file);
        errors.extend(found);

        if errors.is_empty() {
            errors = lowered_right(&l, typed, &crate::lower::lower_to_check).err().unwrap_or_default();
        }

        (errors, l.sources)
    };
    let (mut errors, sources) =
        Some(with(Core::Guessed)).filter(|(e, _)| !lacks_core(e)).unwrap_or_else(|| with(Core::All));
    errors.iter_mut().for_each(CheckError::with_written_names);
    Seen { errors, sources }
}

/// `types` for a file with functions that nothing says the types of, or whose program has errors in
/// other files.
fn types_with_holes(path: &str, source: &str, edited: (&str, &str)) -> Result<(String, MethodFields), BuildError> {
    let (main, text) = program_of(path, source)?;
    let mut holes = Vec::new();

    // A function that calls one without types has an error without it.
    let (borrows, fields) = loop {
        let mut l = link_for_build(&main, &text, false, Some(edited), CratesFor::Run);
        crate::interface::without(&mut l.file.items, &holes);
        let (mut errors, _, typed, _) = check_to_lower(&l.file);

        if errors.is_empty() {
            match lowered_right(&l, typed, &crate::lower::lower_all) {
                Ok(program) => break (program.borrows, program.own_fields),
                Err(e) => errors = e,
            }
        }

        let is_mistake = |e: &CheckError| !is_open(e) && same_file(l.sources.locate(&e.span).0, path);

        if holes.is_empty() && l.errors.is_empty() && errors.iter().any(is_mistake) {
            errors.retain(is_mistake);
            errors.iter_mut().for_each(CheckError::with_written_names);
            return Err(BuildError::Program(errors, l.sources));
        }

        let places: Vec<usize> = errors.iter().map(|e| e.span.start).collect();
        let more = crate::interface::around(&l.file.items, &places);

        // It is about a type, so nothing is known of how the functions take their arguments.
        if more.is_empty() {
            let own = l.sources.files().find(|(file, ..)| same_file(file, path));
            holes = own.map(|(.., part)| crate::interface::functions_in(&l.file.items, &part)).unwrap_or_default();
            break Default::default();
        }

        holes.extend(more);
    };

    let l = link_for_build(&main, &text, false, Some(edited), CratesFor::Run);
    let open = crate::check::open_types::open_types(&l.file, &borrows, &holes, |at, name| l.names.of(at, name));
    Ok((crate::annotate::annotate(path, source, &l.sources, &open), fields))
}

/// The main file of the program that a file belongs to, and its text.
fn program_of(path: &str, source: &str) -> Result<(String, String), BuildError> {
    let Some(main) = crate::program::main_file(Path::new(path)) else { return Ok((path.into(), source.into())) };
    let text = std::fs::read_to_string(&main).map_err(|e| BuildError::Tool(format!("{}: {e}", main.display())))?;
    Ok((main.to_string_lossy().into_owned(), text))
}

fn checked(path: &str, source: &str) -> Result<Translated, BuildError> {
    checked_with(path, source, (path, source))
}

/// `edited` is a file that isn't as the disk has it: this one, or its interface.
fn checked_with(path: &str, source: &str, edited: (&str, &str)) -> Result<Translated, BuildError> {
    let Some(main) = crate::program::main_file(Path::new(path)) else {
        return translate_to_check(path, source, false, Some(edited));
    };
    let text = std::fs::read_to_string(&main).map_err(|e| BuildError::Tool(format!("{}: {e}", main.display())))?;
    // A module and its interface are checked together.
    let module = |file: &str| Path::new(file).with_extension("nz").to_string_lossy().into_owned();
    let own = module(path);
    let is_here = |file: &str| same_file(&module(file), &own);
    let main_path = main.to_string_lossy();
    let done = translate_to_check(&main_path, &text, false, Some(edited));
    let (mut errors, sources) = match done {
        Ok(mut t) => {
            t.warnings.retain(|w| is_here(t.sources.locate(&w.span).0));
            return Ok(t);
        }
        Err(BuildError::Program(errors, sources)) => (errors, sources),
        Err(e) => return Err(e),
    };
    // A line of `package.toml` is about every file of the program.
    let is_manifest = |file: &str| Path::new(file).ends_with("package.toml");
    errors.retain(|e| {
        let file = sources.locate(&e.span).0;
        is_here(file) || is_manifest(file)
    });

    if errors.is_empty() {
        // An error in another file can hide one in this file.
        return Err(BuildError::Elsewhere(format!(
            "`{path}` can't be checked while another file has errors: run `nozomi check {}`",
            main.display()
        )));
    }

    Err(BuildError::Program(errors, sources))
}

/// A main file without errors, and what `check` finds in it.
pub struct Checked {
    pub file: File,
    pub sources: Sources,
    pub warnings: Vec<CheckError>,
    /// Can the engine run it?
    pub runs: bool,
}

/// `check` for a main file.
pub fn check_main(path: &str, source: &str) -> Result<Checked, BuildError> {
    let t = translate_to_check(path, source, false, None)?;
    let starts = std::slice::from_ref(&t.program.main);
    let runs = crate::engine::Ready::new(&t.program, starts, &t.sources, &t.file.library).is_ok();
    Ok(Checked { file: t.file, sources: t.sources, warnings: t.warnings, runs })
}

/// A program without errors, for the interpreter.
pub struct ToRun {
    pub file: File,
    pub sources: Sources,
    pub facts: Facts,
    pub uses_rust: bool,
    /// Would the interpreter change a copy where the program means to change the value itself?
    pub changes_copy: bool,
    /// For the new engine, or what that is missing.
    pub engine: Result<std::sync::Arc<crate::engine::Ready>, String>,
}

/// What is there to run a program without a build.
#[derive(Clone, Copy, PartialEq)]
pub enum Engines {
    /// Only the interpreter.
    Old,
    Both,
}

/// Check a program before it runs. The interpreter needs what the check of the borrows finds, so
/// `nozomi run` refuses what `nozomi build` can't compile yet.
pub fn check_to_run(path: &str, source: &str, with_examples: bool) -> Result<ToRun, BuildError> {
    with_enough_of_core(|core| check_to_run_with(path, source, with_examples, core, None))
        .map(|run| run.expect("only `to_run` stops early"))
}

/// The same, but `None` for a program that surely has to be built. Then the build checks it, and
/// nothing is done twice.
pub fn to_run(path: &str, source: &str, with_examples: bool, engines: Engines) -> Result<Option<ToRun>, BuildError> {
    with_enough_of_core(|core| check_to_run_with(path, source, with_examples, core, Some(engines)))
}

/// Tries it with the modules of `std/core` that the program seems to need, and then with all.
fn with_enough_of_core<T>(work: impl Fn(Core) -> Result<T, BuildError>) -> Result<T, BuildError> {
    match work(Core::Guessed) {
        Err(BuildError::Program(errors, _)) if lacks_core(&errors) => work(Core::All),
        done => done,
    }
}

fn lacks_core(errors: &[CheckError]) -> bool {
    errors.iter().any(|e| e.code == crate::lower::LACKS_CORE)
}

fn check_to_run_with(
    path: &str,
    source: &str,
    with_examples: bool,
    core: Core,
    stops_early_for: Option<Engines>,
) -> Result<Option<ToRun>, BuildError> {
    let crate::link::Linked { mut file, sources, mut errors, names, crates, only_built, read, .. } =
        step("link", || link_with_core(path, source, with_examples, None, CratesFor::Run, core));
    let uses_rust = crates.is_used() || !crates.libraries.crates.is_empty();
    let (mut facts, mut changes_copy) = (Facts::default(), false);

    let is_surely_built = |engines| match engines {
        _ if uses_rust || with_examples && tries_inputs(&file) => true,
        Engines::Old => must_build_without(&file, &only_built),
        Engines::Both => false,
    };

    if errors.is_empty() && stops_early_for.is_some_and(is_surely_built) {
        return Ok(None);
    }

    let mut engine = Err("what this needs".into());
    let lower: &Lower = if with_examples { &crate::lower::lower_tests_to_check } else { &crate::lower::lower_to_check };
    let again = Again {
        path: path.into(),
        source: source.into(),
        lower,
        with_examples,
        edited: Vec::new(),
        crates_for: CratesFor::Run,
        read: read.into(),
    };

    if !errors.is_empty() {
        errors = again.with_one_slip(errors, &sources);
    } else {
        let typed;
        (errors, facts, typed, _) = step("check", || check_to_lower(&file));

        if errors.is_empty() {
            match lowered(&file, typed, &crates, (&sources, &names), lower, &mut |_| ()) {
                Ok(program) => {
                    changes_copy = crate::ownership::keeps_mut_borrow(&program, &file.library);
                    facts.last_calls = crate::ownership::last_calls::in_all(&program);

                    if !uses_rust && stops_early_for != Some(Engines::Old) {
                        engine = step("engine", || {
                            let starts =
                                if with_examples { &program.tests } else { std::slice::from_ref(&program.main) };
                            crate::engine::Ready::new(&program, starts, &sources, &file.library).map(Into::into)
                        });
                    }

                    facts.own_names = program.own_names;
                    facts.copied_windows = program.copied_windows;
                }
                Err(found) if lacks_core(&found.errors) => return Err(BuildError::Program(found.errors, sources)),
                Err(found) => errors = again.with_tried_helps(found, &sources),
            }
        } else {
            errors = again.with_those_beside(errors, (&file, typed, &crates), (&sources, &names));

            if lacks_core(&errors) {
                return Err(BuildError::Program(errors, sources));
            }
        }
    }

    if !errors.is_empty() {
        errors.iter_mut().for_each(CheckError::with_written_names);
        crate::fix::one_error_for_each_edit(&mut errors, &sources);
        return Err(BuildError::Program(errors, sources));
    }

    let is_needed = |item: &Stmt| !only_built.iter().any(|part| part.contains(&crate::link::stmt_span(item).start));
    file.items.retain(is_needed);
    Ok(Some(ToRun { file, sources, facts, uses_rust, changes_copy, engine }))
}

pub(crate) struct Translated {
    pub program: Program,
    pub sources: Sources,
    pub crates: Libraries,
    pub uses_rust: bool,
    pub file: File,
    names: Names,
    pub warnings: Vec<CheckError>,
}

fn translate(path: &str, source: &str, crates_for: CratesFor) -> Result<Translated, BuildError> {
    let t = translate_with(path, source, &crate::lower::lower, false, None, crates_for)?;
    on_its_thread(with_c_libraries(t)?, path)
}

fn translate_tests(path: &str, source: &str) -> Result<Translated, BuildError> {
    let t = translate_with(path, source, &crate::lower::lower_tests, true, None, CratesFor::Run)?;
    on_its_thread(with_c_libraries(t)?, path)
}

/// Finds out whether `package.toml` wants `main` on the thread that the system starts. Only code
/// that Nozomi didn't make can notice that.
fn on_its_thread(mut t: Translated, path: &str) -> Result<Translated, BuildError> {
    let crates = &mut t.program.crates;

    if crates.has_others() && ForBuild::of(Path::new(path)).map_err(BuildError::Tool)?.on_main_thread {
        crates.libraries.on_main_thread = true;

        if cfg!(target_os = "macos") {
            // As large as the linker allows it on ARM. The system gives it memory only when it is used.
            t.crates.native.push("-Clink-arg=-Wl,-stack_size,0x20000000".into());
        }
    }

    Ok(t)
}

/// Finds out where the C libraries of a program are, which only a build needs to know.
pub(crate) fn with_c_libraries(mut t: Translated) -> Result<Translated, BuildError> {
    let mut errors = Vec::new();

    for library in &mut t.crates.c {
        match library.flags() {
            Ok(flags) => t.crates.native.extend(flags),
            Err((message, help)) => {
                errors.push(CheckError { help, ..CheckError::new("c-library", &library.span, message) })
            }
        }
    }

    if errors.is_empty() {
        Ok(t)
    } else {
        Err(BuildError::Program(errors, t.sources))
    }
}

type Lower<'l> = dyn for<'a> Fn(&'a File, Typed<'a>, &'a Crates) -> Result<Program, Vec<CheckError>> + 'l;

pub(crate) fn translate_with(
    path: &str,
    source: &str,
    lower: &Lower,
    with_examples: bool,
    edited: Option<(&str, &str)>,
    crates_for: CratesFor,
) -> Result<Translated, BuildError> {
    let mut t = translate_with_core(path, source, lower, with_examples, edited, crates_for, Core::All)?;
    step("ranges", || crate::ranges::prove(&mut t.program));
    step("in place", || crate::in_place::change(&mut t.program));
    Ok(t)
}

/// The same, only to look for mistakes in. No mistake depends on the ranges, or on what is changed
/// in place.
fn translate_to_check(
    path: &str,
    source: &str,
    with_examples: bool,
    edited: Option<(&str, &str)>,
) -> Result<Translated, BuildError> {
    let lower = &crate::lower::lower_to_check;
    with_enough_of_core(|core| translate_with_core(path, source, lower, with_examples, edited, CratesFor::Run, core))
}

fn translate_with_core(
    path: &str,
    source: &str,
    lower: &Lower,
    with_examples: bool,
    edited: Option<(&str, &str)>,
    crates_for: CratesFor,
    core: Core,
) -> Result<Translated, BuildError> {
    let mut done = translate_program(path, source, lower, with_examples, edited, crates_for, core);

    match &mut done {
        Ok(t) => t.warnings.iter_mut().for_each(CheckError::with_written_names),
        Err(BuildError::Program(errors, sources)) => {
            errors.iter_mut().for_each(CheckError::with_written_names);
            crate::fix::one_error_for_each_edit(errors, sources);
        }
        Err(_) => {}
    }

    done
}

fn translate_program(
    path: &str,
    source: &str,
    lower: &Lower,
    with_examples: bool,
    edited: Option<(&str, &str)>,
    crates_for: CratesFor,
    core: Core,
) -> Result<Translated, BuildError> {
    let crate::link::Linked { file, sources, errors, names, crates, warnings, read, .. } =
        step("link", || link_with_core(path, source, with_examples, edited, crates_for.clone(), core));
    let again = Again {
        path: path.into(),
        source: source.into(),
        lower,
        with_examples,
        edited: edited.map(|(file, text)| (file.into(), text.into())).into_iter().collect(),
        crates_for,
        read: read.into(),
    };

    if !errors.is_empty() {
        return Err(BuildError::Program(again.with_one_slip(errors, &sources), sources));
    }

    let (mut errors, _, typed, mut found) = step("check", || check_to_lower(&file));

    if !errors.is_empty() {
        errors = again.with_those_beside(errors, (&file, typed, &crates), (&sources, &names));
        return Err(BuildError::Program(errors, sources));
    }

    let mut program = match lowered(&file, typed, &crates, (&sources, &names), lower, &mut |_| ()) {
        Ok(program) => program,
        Err(found) if lacks_core(&found.errors) => return Err(BuildError::Program(found.errors, sources)),
        Err(found) => return Err(BuildError::Program(again.with_tried_helps(found, &sources), sources)),
    };

    step("unread", || crate::unread::leave_out(&mut program));
    found.warnings.extend(warnings);
    found.warnings.append(&mut program.warnings);
    let warnings = step("warnings", || {
        found.warnings.extend(crate::ownership::warnings(&mut program, &file.library));
        crate::lint::settle(found, &program.borrows, &file, &sources)
    });
    let uses_rust = crates.is_used() || !crates.libraries.crates.is_empty();
    Ok(Translated { program, sources, crates: crates.libraries, uses_rust, file, names, warnings })
}

/// How a program with errors about ownership was checked, to check it again with an edit.
struct Again<'a> {
    path: String,
    source: String,
    lower: &'a Lower<'a>,
    with_examples: bool,
    edited: tried::Edited,
    crates_for: CratesFor,
    /// About its crates. Each check takes it, and leaves it for the next.
    read: RefCell<AlreadyRead>,
}

impl Again<'_> {
    fn with_tried_helps(&self, found: tried::Found, sources: &Sources) -> Vec<CheckError> {
        self.with_helps_beside(found, sources, 0)
    }

    /// The same for the errors beside so many wrong types.
    fn with_helps_beside(&self, mut found: tried::Found, sources: &Sources, wrong_types: usize) -> Vec<CheckError> {
        found.errors.iter_mut().for_each(CheckError::with_written_names);
        tried::keep_what_helps(&mut found, sources, &|edited| {
            self.check_moved(edited, sources, &|| true, wrong_types).expect("nobody stops it")
        });
        found.errors
    }

    /// The wrong types, or the one sign that all of them come from. And what is wrong with who owns
    /// what in the functions that have nothing to do with them.
    fn with_those_beside<'a>(
        &self,
        mut errors: Vec<CheckError>,
        (file, typed, crates): (&'a File, Typed<'a>, &'a Crates),
        (sources, names): (&Sources, &Names),
    ) -> Vec<CheckError> {
        self.read.borrow_mut().name_what_is_near(&mut errors);
        crate::fix::write_fixes(&mut errors, sources);

        if let Some(slip) = one_slip(&errors, sources, &|edited| Some(self.check(edited))) {
            return vec![slip];
        }

        match beside(&errors, file, typed, crates, (sources, names), self.lower, &mut |_| ()) {
            Some(Err(found)) if lacks_core(&found.errors) => found.errors,
            Some(Err(found)) => {
                let found = self.with_helps_beside(found, sources, errors.len());
                in_order(errors, found)
            }
            _ => errors,
        }
    }

    fn with_one_slip(&self, mut errors: Vec<CheckError>, sources: &Sources) -> Vec<CheckError> {
        settle(&mut errors, sources, &|edited| self.check_moved(edited, sources, &|| true, 0));
        let slip = one_slip(&errors, sources, &|edited| Some(self.check(edited)));
        slip.map_or(errors, |slip| vec![slip])
    }

    fn check(&self, edited: tried::Edited) -> tried::Found {
        self.check_while(edited, &|| true).expect("nobody stops it")
    }

    /// The same, with the places that the errors have if the files stay in the order of `sources`.
    /// The first check can have left out a part of the library, which comes before the modules.
    fn check_moved(
        &self,
        edited: tried::Edited,
        sources: &Sources,
        goes_on: &dyn Fn() -> bool,
        wrong_types: usize,
    ) -> Option<tried::Found> {
        let (mut found, after) = self.check_with_sources(edited.clone(), goes_on, wrong_types)?;
        let of_file = |path: &str| sources.files().find(|f| same_file(f.0, path));
        let grown = |before: usize| -> isize {
            let all = edited.iter().filter_map(|(path, new)| Some((of_file(path)?, new)));
            all.filter(|((_, _, at), _)| at.start < before)
                .map(|((_, old, _), new)| new.len() as isize - old.len() as isize)
                .sum()
        };
        let moved = |span: &mut Span| {
            if span.end > after.whole().len() {
                return;
            }

            let (path, _, inside) = after.locate(span);

            if let Some((_, _, at)) = of_file(path) {
                let start = at.start.saturating_add_signed(grown(at.start)) + inside.start;
                *span = start..start + inside.len();
            }
        };

        for e in &mut found.errors {
            moved(&mut e.span);
            e.notes.iter_mut().for_each(|(at, _)| moved(at));
        }

        Some(found)
    }

    /// `None` once `goes_on` says no.
    fn check_while(&self, edited: tried::Edited, goes_on: &dyn Fn() -> bool) -> Option<tried::Found> {
        self.check_with_sources(edited, goes_on, 0).map(|checked| checked.0)
    }

    /// With `wrong_types` the program had so many before the edit, and the errors beside them are
    /// wanted.
    fn check_with_sources(
        &self,
        mut edited: tried::Edited,
        goes_on: &dyn Fn() -> bool,
        wrong_types: usize,
    ) -> Option<(tried::Found, Sources)> {
        let main = edited.iter().find(|(file, _)| same_file(file, &self.path));
        let source = main.map_or(&self.source, |(_, text)| text).to_string();

        for (file, text) in &self.edited {
            if !edited.iter().any(|(other, _)| same_file(other, file)) {
                edited.push((file.clone(), text.clone()));
            }
        }

        if !goes_on() {
            return None;
        }

        let (crates_for, read) = (self.crates_for.clone(), self.read.take());
        let linked = link_edited(&self.path, &source, self.with_examples, &edited, crates_for, read);
        self.read.replace(linked.read);
        let mut found = tried::Found { errors: linked.errors, step: Step::Types };

        if found.errors.is_empty() {
            if !goes_on() {
                return None;
            }

            let (errors, _, typed, _) = check_to_lower(&linked.file);
            let texts = (&linked.sources, &linked.names);

            if errors.is_empty() {
                if !goes_on() {
                    return None;
                }

                let done = lowered(&linked.file, typed, &linked.crates, texts, self.lower, &mut |_| ());
                found = done.err().unwrap_or(found);
            } else if errors.len() > wrong_types {
                found.errors = errors;
            } else if let Some(done) =
                beside(&errors, &linked.file, typed, &linked.crates, texts, self.lower, &mut |_| ())
            {
                found = done.err().unwrap_or(found);
            }
        }

        found.errors.iter_mut().for_each(CheckError::with_written_names);
        Some((found, linked.sources))
    }
}

/// The same for a program with these wrong types. The functions that have to do with them are left
/// out, and there is nothing if nobody knows which ones those are.
fn beside<'a>(
    wrong_types: &[CheckError],
    file: &'a File,
    mut typed: Typed<'a>,
    crates: &'a Crates,
    texts: (&Sources, &Names),
    lower: &Lower,
    see: &mut dyn FnMut(&Program),
) -> Option<Result<Program, tried::Found>> {
    typed.leave_out(wrong_types, &file.library).then(|| lowered(file, typed, crates, texts, lower, see))
}

/// A later step can find a mistake of the first one again.
fn in_order(mut errors: Vec<CheckError>, mut more: Vec<CheckError>) -> Vec<CheckError> {
    let overlap = |a: &CheckError, b: &CheckError| a.span.start < b.span.end && b.span.start < a.span.end;
    more.retain(|e| !errors.iter().any(|known| overlap(known, e) && known.message == e.message));
    errors.extend(more);
    errors.sort_by_key(|e| e.span.start);
    errors
}

/// The core of a program that the type checker found nothing wrong in, or what is wrong
/// with who owns what. `see` gets the program once it is known what everything borrows, right or not.
fn lowered<'a>(
    file: &'a File,
    typed: Typed<'a>,
    crates: &'a Crates,
    (sources, names): (&Sources, &Names),
    lower: &Lower,
    see: &mut dyn FnMut(&Program),
) -> Result<Program, tried::Found> {
    let writes_length = typed.writes_length;
    let mut program = step("lower", || lower(file, typed, crates)).map_err(|mut errors| {
        for e in &mut errors {
            e.fix = e.fix.take().map(|f| f.keep_parens(|span| sources.text(span).to_string()));
        }

        crate::fix::write_copies(&mut errors, sources, names);
        tried::Found { errors, step: Step::Lowering }
    })?;

    let mut errors = step("ownership", || {
        let mut unused = program.unused.take();
        let parts = std::iter::once(&mut program).chain(unused.as_deref_mut());
        let mut errors = Vec::new();

        for part in parts {
            crate::ownership::find_lending(part, &file.library);
            errors.extend(crate::ownership::check(part, &file.library));
        }

        program.unused = unused;
        errors.retain(|e| program.beside.as_ref().is_none_or(|beside| beside.is_sure(e)));
        errors.sort_by_key(|e| (e.span.start, e.span.end));
        errors.dedup_by(|a, b| a.span == b.span && a.code == b.code);
        errors
    });
    see(&program);

    for e in &mut errors {
        let text = |span: &Span| sources.text(span).to_string();
        e.fix = e.fix.take().filter(|f| f.fits(text));
    }

    crate::fix::write_copies(&mut errors, sources, names);

    if !errors.is_empty() {
        return Err(tried::Found { errors, step: Step::Ownership });
    }

    let mut errors = crate::lengths::check(writes_length, file, &program);
    program.unused = None;

    if errors.is_empty() {
        errors = crate::rust::constants::check(&program, sources, &crates.libraries);
    }

    if !errors.is_empty() {
        return Err(tried::Found { errors, step: Step::Ownership });
    }

    crate::ownership::split_handlers(&mut program);
    crate::ownership::find_last_calls(&mut program, &file.library);
    Ok(program)
}

/// Owned results of checking a program once, for editor features (`nozomi lsp`).
pub struct Analysis {
    pub main_path: String,
    pub file: File,
    pub sources: Sources,
    pub names: Names,
    pub errors: Vec<CheckError>,
    /// Could the program be read, and are all names there?
    pub are_names_right: bool,
    /// All `errors` are about ownership then.
    pub are_types_right: bool,
    /// The one that has found the errors. Nobody has looked for those of a later one.
    pub step: Step,
    /// All errors of the step that found them, if nothing was tried yet: their edits, or for
    /// `Step::Types` what may be missing around the first one.
    untried: Option<(Again<'static>, tried::Found)>,
    /// The errors beside wrong types, if nothing was tried yet: their edits.
    untried_beside: Option<tried::Found>,
    has_looked_for_slip: bool,
    /// See `look_beside`.
    pub has_looked_beside: bool,
    pub warnings: Vec<CheckError>,
    /// Do `borrows` and `own_fields` also have what is inside the functions of `std/core`?
    knows_core: bool,
    pub expr_types: HashMap<(usize, usize, u8), Ty>,
    /// See `Typed::pats`.
    pub pats: HashMap<Span, Ty>,
    pub fn_types: HashMap<Span, Ty>,
    pub self_types: HashMap<Span, Ty>,
    pub params: Vec<(String, Vec<String>)>,
    /// See `Typed::numbers`.
    pub numbers: HashMap<u32, &'static str>,
    pub borrows: HashMap<usize, Type>,
    /// Beside wrong types: the functions that `borrows` can miss something of.
    unsure: Vec<Span>,
    /// An error has kept them from being found, so these are of an earlier check.
    pub has_old_borrows: bool,
    /// See `Typed::led`.
    pub led: HashMap<Span, usize>,
    /// See `Typed::versions`.
    pub versions: HashMap<Span, String>,
    pub own_fields: MethodFields,
    pub variants: HashMap<Span, String>,
    /// See `Facts::made_errors`.
    pub made_errors: HashMap<Span, Ty>,
    pub interface_spans: HashMap<Span, Span>,
    pub mod_targets: Vec<(Span, Span)>,
    pub use_targets: Vec<(Span, UseTarget)>,
    pub module_scopes: Vec<ModuleScope>,
}

impl Analysis {
    /// Leaves the edits that `nozomi check` shows for the errors. That takes as long as a check, so
    /// it is only for someone who asks for them.
    pub fn try_edits(&mut self) {
        if let (Some((again, types)), Some(found)) = (&self.untried, self.untried_beside.take()) {
            let found = again.with_helps_beside(found, &self.sources, types.errors.len());
            self.errors = in_order(types.errors.clone(), found);
            crate::fix::one_error_for_each_edit(&mut self.errors, &self.sources);
        }

        if let Some((again, found)) = self.untried.take_if(|(_, found)| found.step != Step::Types) {
            self.errors = again.with_tried_helps(found, &self.sources);
            crate::fix::one_error_for_each_edit(&mut self.errors, &self.sources);
        }
    }

    /// With a wrong type somewhere, nobody finds out what is borrowed. Most of it is as it was
    /// `before`, so that is taken from there for the text that hasn't changed.
    pub fn keep_borrows(&mut self, before: &Analysis) {
        if self.errors.is_empty() || !self.borrows.is_empty() {
            return;
        }

        let (old, new) = (before.sources.whole().as_bytes(), self.sources.whole().as_bytes());
        let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let most = old.len().min(new.len()) - start;
        let end = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a == b).count();

        let place = |at: usize| match at {
            _ if at < start => Some(at),
            _ if at >= old.len() - end => Some(at + new.len() - old.len()),
            _ => None,
        };
        let kept = before.borrows.iter().filter_map(|(at, ty)| Some((place(*at)?, ty.clone())));
        self.borrows = kept.collect();
        self.own_fields = before.own_fields.clone();
        self.has_old_borrows = true;
    }

    /// For someone who looks into a file of `std/core`. That takes as long as a check, so nobody else
    /// waits for it.
    pub fn look_into_core(&mut self, source: &str, open: &HashMap<PathBuf, String>) {
        if !self.knows_core {
            let whole = analyze_with(&self.main_path, source, open, || true, true, true);
            (self.borrows, self.own_fields, self.knows_core) = (whole.borrows, whole.own_fields, true);
        }
    }

    /// Beside wrong types, also finds the errors and warnings about ownership. That takes as long as a
    /// check, so it waits until nobody types. Gives the step that has found those, or nothing once
    /// `goes_on` says no.
    pub fn look_beside(
        &mut self,
        source: &str,
        open: &HashMap<PathBuf, String>,
        goes_on: &dyn Fn() -> bool,
    ) -> Option<Step> {
        let whole = analyze_with(&self.main_path, source, open, goes_on, self.knows_core, true);

        if !goes_on() {
            return None;
        }

        (self.errors, self.warnings, self.untried_beside) = (whole.errors, whole.warnings, whole.untried_beside);

        if !whole.borrows.is_empty() {
            // Of the function that has the wrong type, only an earlier check knows more.
            let is_unsure = |at: &usize| whole.unsure.iter().any(|part| part.contains(at));
            self.borrows.retain(|at, _| is_unsure(at));
            self.borrows.extend(whole.borrows);
            self.own_fields = whole.own_fields;
        }

        self.has_looked_beside = true;
        Some(self.untried_beside.as_ref().map_or(Step::Ownership, |found| found.step))
    }

    /// Can all errors come from one sign or space, and nobody has looked?
    pub fn may_have_one_slip(&self) -> bool {
        !self.has_looked_for_slip && self.untried.is_some() && self.step == Step::Types
    }

    /// Leaves only the error that `nozomi check` shows for one sign or space, if there is one. It
    /// checks the program many times, and stops once `goes_on` says no. Then it can start again.
    pub fn find_one_slip(&mut self, goes_on: &dyn Fn() -> bool) -> bool {
        if !self.may_have_one_slip() {
            return false;
        }

        let Some((again, found)) = &self.untried else { return false };
        let slip = one_slip(&found.errors, &self.sources, &|edited| again.check_while(edited, goes_on));

        if slip.is_none() && !goes_on() {
            return false;
        }

        self.has_looked_for_slip = true;

        if let Some(slip) = slip {
            self.errors = vec![slip];
            self.untried = None;
            return true;
        }

        let sources = &self.sources;
        settle(&mut self.errors, sources, &|edited| again.check_moved(edited, sources, goes_on, 0))
    }

    /// Does an interface hide this method, or this field, from the code at `at`?
    pub fn is_hidden(&self, of: &str, member: &str, is_field: bool, at: usize) -> bool {
        let Some(i) = self.file.interfaces.iter().find(|i| i.types.contains_key(of)) else { return false };
        let has = |parts: &[Span]| parts.iter().any(|part| part.contains(&at));

        if has(&i.inside) {
            return false;
        }

        let listed = &i.types[of];

        if is_field {
            return !listed.fields;
        }

        !listed.methods.contains(member) || listed.in_package.contains(member) && !has(&i.package)
    }

    /// Does the interface of its module leave out this function or type, which
    /// is defined at `def`, for the code at `at`?
    pub fn is_item_hidden(&self, full: &str, def: usize, at: usize) -> bool {
        let has = |parts: &[Span], at: usize| parts.iter().any(|part| part.contains(&at));
        self.file
            .interfaces
            .iter()
            .any(|i| !i.file.is_empty() && has(&i.inside, def) && !has(&i.inside, at) && !i.functions.contains(full))
    }
}

/// Distinguishes AST expressions that share the same source span (for example a
/// shorthand `.field` closure and its inner field access).
pub fn expr_kind_tag(kind: &ExprKind) -> u8 {
    match kind {
        ExprKind::Closure { .. } => 1,
        ExprKind::Field(..) => 2,
        ExprKind::Name(_) => 3,
        ExprKind::Call(..) => 4,
        ExprKind::Variant(_) => 5,
        // A select block shares its span with the await for its event.
        ExprKind::Block(_) => 6,
        _ => 0,
    }
}

/// Check the program that `path` belongs to, reading any unsaved files from
/// `open`. Runs type checking even after syntax/link errors (catching panics) so
/// hover and go-to-definition still work on the valid parts of a broken file.
pub fn analyze(path: &str, source: &str, open: &HashMap<PathBuf, String>) -> Analysis {
    analyze_with(path, source, open, || true, false, true)
}

/// The same, but once `goes_on` says no, it stops after the names and types: then there are no
/// warnings, and no errors about ownership. Those take most of the time. Beside wrong types
/// it also leaves them to `look_beside`.
pub fn analyze_while(
    path: &str,
    source: &str,
    open: &HashMap<PathBuf, String>,
    goes_on: impl Fn() -> bool,
) -> Analysis {
    analyze_with(path, source, open, goes_on, false, false)
}

fn analyze_with(
    path: &str,
    source: &str,
    open: &HashMap<PathBuf, String>,
    goes_on: impl Fn() -> bool,
    knows_core: bool,
    looks_beside: bool,
) -> Analysis {
    let lower = if knows_core { crate::lower::lower_all } else { crate::lower::lower_to_check };
    let (main_path, main_source) = match main_file_with(Path::new(path), open) {
        Some(main) => {
            let main_str = main.to_string_lossy().into_owned();
            let text = open
                .iter()
                .find(|(p, _)| same_file(&p.to_string_lossy(), &main_str))
                .map(|(_, t)| t.clone())
                .or_else(|| std::fs::read_to_string(&main).ok());
            match text {
                Some(t) => (main_str, t),
                None => (path.to_string(), source.to_string()),
            }
        }
        None => (path.to_string(), source.to_string()),
    };

    let mut edited: Vec<(String, String)> =
        open.iter().map(|(p, t)| (p.to_string_lossy().into_owned(), t.clone())).collect();
    if !edited.iter().any(|(p, _)| same_file(p, path)) {
        edited.push((path.to_string(), source.to_string()));
    }

    let crate::link::Linked {
        file,
        sources,
        errors: mut link_errors,
        names,
        crates,
        warnings: link_warnings,
        interface_spans,
        mod_targets,
        use_targets,
        module_scopes,
        mut read,
        ..
    } = link_with_open(&main_path, &main_source, &edited);

    let mut expr_types = HashMap::new();
    let mut pats = HashMap::new();
    let mut fn_types = HashMap::new();
    let mut self_types = HashMap::new();
    let mut params = Vec::new();
    let mut numbers = HashMap::new();
    let mut led = HashMap::new();
    let mut versions = HashMap::new();
    let mut borrows = HashMap::new();
    let mut own_fields = HashMap::new();
    let mut unsure = Vec::new();
    let mut variants = HashMap::new();
    let mut made_errors = HashMap::new();
    let mut untried = Some(Step::Types);
    let mut untried_beside: Option<tried::Found> = None;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let are_names_right = link_errors.is_empty();
    let mut are_types_right = false;

    if !link_errors.is_empty() {
        // Still try to gather types for the valid parts of the file.
        let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (_, facts, typed, _) = check_file_typed(&file);
            let mut et = HashMap::new();
            let mut ft = HashMap::new();
            let mut st = HashMap::new();
            collect_typed_stmts(&file.items, &typed, &mut et, &mut ft, &mut st);
            numbers = typed.numbers;
            (et, typed.pats, ft, st, typed.params, typed.led, typed.versions, facts.variants, facts.made_errors)
        }));

        match checked {
            Ok((et, pt, ft, st, ps, steps, chosen, vs, made)) => {
                expr_types = et;
                pats = pt;
                fn_types = ft;
                self_types = st;
                params = ps;
                led = steps;
                versions = chosen;
                variants = vs;
                made_errors = made;
            }
            Err(_) => {
                eprintln!("nozomi lsp: compiler panicked while recovering types for broken file `{path}`");
            }
        }

        errors.append(&mut link_errors);
    } else {
        let check = if looks_beside { check_for_editor } else { check_file_typed };
        let (mut type_errors, facts, typed, mut found) = check(&file);
        read.name_what_is_near(&mut type_errors);
        crate::fix::write_fixes(&mut type_errors, &sources);
        collect_typed_stmts(&file.items, &typed, &mut expr_types, &mut fn_types, &mut self_types);
        pats = typed.pats.clone();
        params = typed.params.clone();
        numbers = typed.numbers.clone();
        led = typed.led.clone();
        versions = typed.versions.clone();
        variants = facts.variants;
        made_errors = facts.made_errors;

        are_types_right = type_errors.is_empty();

        if !goes_on() || !are_types_right && !looks_beside {
            errors = type_errors;
        } else if !are_types_right {
            let mut see = |program: &Program| {
                (borrows, own_fields) = (program.borrows.clone(), program.own_fields.clone());
                unsure = program.beside.as_ref().map(crate::lower::Beside::functions).unwrap_or_default();
            };

            match beside(&type_errors, &file, typed, &crates, (&sources, &names), &lower, &mut see) {
                Some(Ok(mut program)) => {
                    found.warnings.append(&mut program.warnings);
                    found.warnings.extend(crate::ownership::warnings(&mut program, &file.library));
                    warnings = crate::lint::settle(found, &program.borrows, &file, &sources);
                    let beside = program.beside.unwrap_or_default();
                    // What it expects can be in a function that nobody looked at.
                    warnings.retain(|w| beside.is_sure(w) && w.code != "unmet-expect");
                    warnings.retain(|w| !crate::lint::PEDANTIC.contains(&w.code));
                }
                Some(Err(found)) => untried_beside = Some(found),
                None => {}
            }

            errors = type_errors;
        } else {
            let writes_length = typed.writes_length;

            match lower(&file, typed, &crates) {
                Err(mut lower_errors) => {
                    for e in &mut lower_errors {
                        e.fix = e.fix.take().map(|f| f.keep_parens(|span| sources.text(span).to_string()));
                    }

                    crate::fix::write_copies(&mut lower_errors, &sources, &names);
                    errors = lower_errors;
                    untried = Some(Step::Lowering);
                }
                Ok(mut program) => {
                    crate::ownership::find_lending(&mut program, &file.library);
                    let mut own_errors = crate::ownership::check(&mut program, &file.library);

                    if own_errors.is_empty() {
                        own_errors = crate::lengths::check(writes_length, &file, &program);
                    }

                    if own_errors.is_empty() {
                        own_errors = crate::rust::constants::check(&program, &sources, &crates.libraries);
                    }

                    borrows = std::mem::take(&mut program.borrows);
                    own_fields = std::mem::take(&mut program.own_fields);

                    if !own_errors.is_empty() {
                        for e in &mut own_errors {
                            let text = |span: &Span| sources.text(span).to_string();
                            e.fix = e.fix.take().filter(|f| f.fits(text));
                        }

                        crate::fix::write_copies(&mut own_errors, &sources, &names);
                        errors = own_errors;
                        untried = Some(Step::Ownership);
                    } else {
                        found.warnings.extend(link_warnings);
                        found.warnings.append(&mut program.warnings);
                        found.warnings.extend(crate::ownership::warnings(&mut program, &file.library));
                        warnings = crate::lint::settle(found, &borrows, &file, &sources);
                        warnings.retain(|w| !crate::lint::PEDANTIC.contains(&w.code));
                    }
                }
            }
        }
    }

    errors.iter_mut().for_each(CheckError::with_written_names);
    warnings.iter_mut().for_each(CheckError::with_written_names);

    let again = Again {
        path: main_path.clone(),
        source: main_source,
        lower: &crate::lower::lower_to_check,
        with_examples: false,
        edited,
        crates_for: CratesFor::Run,
        read: read.into(),
    };
    let untried = untried.filter(|_| !errors.is_empty());
    let step = untried.unwrap_or(Step::Ownership);
    let untried = untried.map(|step| (again, tried::Found { errors: errors.clone(), step }));

    if let Some(found) = &mut untried_beside {
        found.errors.iter_mut().for_each(CheckError::with_written_names);
        errors = in_order(errors, found.errors.clone());
    }

    crate::fix::one_error_for_each_edit(&mut errors, &sources);

    Analysis {
        untried,
        untried_beside,
        has_looked_for_slip: false,
        has_looked_beside: looks_beside,
        main_path,
        file,
        sources,
        names,
        errors,
        are_names_right,
        are_types_right,
        step,
        warnings,
        knows_core,
        expr_types,
        pats,
        fn_types,
        self_types,
        params,
        numbers,
        borrows,
        unsure,
        has_old_borrows: false,
        led,
        versions,
        own_fields,
        variants,
        made_errors,
        interface_spans,
        mod_targets,
        use_targets,
        module_scopes,
    }
}

fn collect_typed_stmts(
    stmts: &[Stmt],
    typed: &Typed<'_>,
    exprs: &mut HashMap<(usize, usize, u8), Ty>,
    fns: &mut HashMap<Span, Ty>,
    self_types: &mut HashMap<Span, Ty>,
) {
    for s in stmts {
        match s {
            Stmt::Let { pat, value, else_, .. } => {
                collect_typed_pat(pat, typed, exprs, fns, self_types);
                collect_typed_expr(value, typed, exprs, fns, self_types);

                if let Some(e) = else_ {
                    collect_typed_expr(e, typed, exprs, fns, self_types);
                }
            }
            Stmt::Fns { fns: defs, .. } => {
                for f in defs {
                    collect_typed_fn(f, typed, exprs, fns, self_types);
                }
            }
            Stmt::Impl(imp) => collect_typed_stmts(&imp.items, typed, exprs, fns, self_types),
            Stmt::Trait(tr) => collect_typed_stmts(&tr.items, typed, exprs, fns, self_types),
            Stmt::Const { value, .. } => collect_typed_expr(value, typed, exprs, fns, self_types),
            Stmt::Assign { target, value, .. } => {
                collect_typed_expr(target, typed, exprs, fns, self_types);
                collect_typed_expr(value, typed, exprs, fns, self_types);
            }
            Stmt::For { pat, iter, body, .. } => {
                collect_typed_pat(pat, typed, exprs, fns, self_types);
                collect_typed_expr(iter, typed, exprs, fns, self_types);
                collect_typed_expr(body, typed, exprs, fns, self_types);
            }
            Stmt::While { cond, body, .. } => {
                collect_typed_expr(cond, typed, exprs, fns, self_types);
                collect_typed_expr(body, typed, exprs, fns, self_types);
            }
            Stmt::Return { value, guard, .. } => {
                if let Some(v) = value {
                    collect_typed_expr(v, typed, exprs, fns, self_types);
                }

                if let Some(g) = guard {
                    collect_typed_expr(g, typed, exprs, fns, self_types);
                }
            }
            Stmt::Continue { guard, .. } | Stmt::Break { guard, .. } => {
                if let Some(g) = guard {
                    collect_typed_expr(g, typed, exprs, fns, self_types);
                }
            }
            Stmt::Fail { value, guard, .. } => {
                collect_typed_expr(value, typed, exprs, fns, self_types);

                if let Some(g) = guard {
                    collect_typed_expr(g, typed, exprs, fns, self_types);
                }
            }
            Stmt::Expr(e) => collect_typed_expr(e, typed, exprs, fns, self_types),
            _ => {}
        }
    }
}

fn collect_typed_fn(
    f: &FnDef,
    typed: &Typed<'_>,
    exprs: &mut HashMap<(usize, usize, u8), Ty>,
    fns: &mut HashMap<Span, Ty>,
    self_types: &mut HashMap<Span, Ty>,
) {
    if let Some(ty) = typed.fns.get(&(f as *const FnDef)) {
        fns.insert(f.span.clone(), ty.clone());
    }

    if let Some(ty) = typed.self_types.get(&(f as *const FnDef)) {
        self_types.insert(f.span.clone(), ty.clone());
    }

    for p in &f.params {
        collect_typed_pat(&p.pat, typed, exprs, fns, self_types);

        if let Some(d) = &p.default {
            collect_typed_expr(d, typed, exprs, fns, self_types);
        }
    }

    collect_typed_expr(&f.body, typed, exprs, fns, self_types);
}

fn collect_typed_pat(
    p: &Pat,
    typed: &Typed<'_>,
    exprs: &mut HashMap<(usize, usize, u8), Ty>,
    fns: &mut HashMap<Span, Ty>,
    self_types: &mut HashMap<Span, Ty>,
) {
    match &p.kind {
        PatKind::Lit(e) => collect_typed_expr(e, typed, exprs, fns, self_types),
        PatKind::Range { start, end, .. } => {
            collect_typed_expr(start, typed, exprs, fns, self_types);
            collect_typed_expr(end, typed, exprs, fns, self_types);
        }
        PatKind::Tuple(ps) | PatKind::Or(ps) => {
            ps.iter().for_each(|p| collect_typed_pat(p, typed, exprs, fns, self_types))
        }
        PatKind::Variant { args, record, .. } => {
            args.iter().for_each(|p| collect_typed_pat(p, typed, exprs, fns, self_types));

            if let Some((fs, _)) = record {
                fs.iter().for_each(|(_, p)| collect_typed_pat(p, typed, exprs, fns, self_types));
            }
        }
        PatKind::Struct { fields, .. } => {
            fields.iter().for_each(|(_, p)| collect_typed_pat(p, typed, exprs, fns, self_types))
        }
        PatKind::Slice { before, after, .. } => {
            before.iter().chain(after).for_each(|p| collect_typed_pat(p, typed, exprs, fns, self_types))
        }
        PatKind::As(inner, _) => collect_typed_pat(inner, typed, exprs, fns, self_types),
        _ => {}
    }
}

fn collect_typed_expr(
    e: &Expr,
    typed: &Typed<'_>,
    exprs: &mut HashMap<(usize, usize, u8), Ty>,
    fns: &mut HashMap<Span, Ty>,
    self_types: &mut HashMap<Span, Ty>,
) {
    if let Some(ty) = typed.exprs.get(&(e as *const Expr)) {
        exprs.insert((e.span.start, e.span.end, expr_kind_tag(&e.kind)), ty.clone());
    }

    match &e.kind {
        ExprKind::Str(parts) | ExprKind::Tagged { parts, .. } => {
            for p in parts {
                if let StrPart::Hole { expr, .. } = p {
                    collect_typed_expr(expr, typed, exprs, fns, self_types);
                }
            }
        }
        ExprKind::Field(base, _) => collect_typed_expr(base, typed, exprs, fns, self_types),
        ExprKind::Call(f, args) => {
            collect_typed_expr(f, typed, exprs, fns, self_types);
            args.iter().for_each(|a| collect_typed_expr(&a.value, typed, exprs, fns, self_types));
        }
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            collect_typed_expr(a, typed, exprs, fns, self_types);
            collect_typed_expr(b, typed, exprs, fns, self_types);
        }
        ExprKind::Range { start, end, .. } => {
            collect_typed_expr(start, typed, exprs, fns, self_types);
            collect_typed_expr(end, typed, exprs, fns, self_types);
        }
        ExprKind::Unary(_, a)
        | ExprKind::Ref { expr: a, .. }
        | ExprKind::Move(a)
        | ExprKind::Dyn(a)
        | ExprKind::Unsafe(a)
        | ExprKind::Await(a) => collect_typed_expr(a, typed, exprs, fns, self_types),
        ExprKind::Tuple(xs) | ExprKind::Array(xs) => {
            xs.iter().for_each(|x| collect_typed_expr(x, typed, exprs, fns, self_types))
        }
        ExprKind::Struct { fields, .. } => {
            fields.iter().for_each(|(_, v)| collect_typed_expr(v, typed, exprs, fns, self_types))
        }
        ExprKind::RecordUpdate { base, fields } => {
            collect_typed_expr(base, typed, exprs, fns, self_types);
            fields.iter().for_each(|(_, v)| collect_typed_expr(v, typed, exprs, fns, self_types));
        }
        ExprKind::Closure { params, body, .. } => {
            params.iter().for_each(|p| collect_typed_pat(p, typed, exprs, fns, self_types));
            collect_typed_expr(body, typed, exprs, fns, self_types);
        }
        ExprKind::Function(arms) => {
            for a in arms {
                collect_typed_pat(&a.pat, typed, exprs, fns, self_types);

                if let Some(g) = &a.guard {
                    collect_typed_expr(g, typed, exprs, fns, self_types);
                }

                collect_typed_expr(&a.body, typed, exprs, fns, self_types);
            }
        }
        ExprKind::If { cond, then, else_ } => {
            collect_typed_expr(cond, typed, exprs, fns, self_types);
            collect_typed_expr(then, typed, exprs, fns, self_types);

            if let Some(el) = else_ {
                collect_typed_expr(el, typed, exprs, fns, self_types);
            }
        }
        ExprKind::IfLet { pat, value, then, else_ } => {
            collect_typed_pat(pat, typed, exprs, fns, self_types);
            collect_typed_expr(value, typed, exprs, fns, self_types);
            collect_typed_expr(then, typed, exprs, fns, self_types);

            if let Some(el) = else_ {
                collect_typed_expr(el, typed, exprs, fns, self_types);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            collect_typed_expr(scrutinee, typed, exprs, fns, self_types);

            for a in arms {
                collect_typed_pat(&a.pat, typed, exprs, fns, self_types);

                if let Some(g) = &a.guard {
                    collect_typed_expr(g, typed, exprs, fns, self_types);
                }

                collect_typed_expr(&a.body, typed, exprs, fns, self_types);
            }
        }
        ExprKind::Block(stmts) => collect_typed_stmts(stmts, typed, exprs, fns, self_types),
        ExprKind::Try { expr, label } => {
            collect_typed_expr(expr, typed, exprs, fns, self_types);

            match label {
                Some(TryLabel::Context(c) | TryLabel::Error(c)) => collect_typed_expr(c, typed, exprs, fns, self_types),
                Some(TryLabel::Variant { payload: Some(p), .. }) => {
                    collect_typed_expr(p, typed, exprs, fns, self_types)
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// What `rustc` says when something is still borrowed.
const BORROWED: [&str; 7] = ["E0499", "E0502", "E0505", "E0506", "E0515", "E0597", "E0716"];

/// A program that was compiled, and the Rust it became.
pub struct Built {
    pub tests: Vec<Test>,
    pub rust: crate::rust::Output,
    pub sources: Sources,
    /// Where the standard library is in `sources`.
    pub library: Vec<Span>,
    pub uses_crates: bool,
    pub uses_c: bool,
    pub warnings: Vec<CheckError>,
    /// The machine code of a program that was compiled in pieces.
    pub pieces: Vec<PathBuf>,
}

/// Compile a program to `out`. The generated Rust stays in `work` as `main.rs`, unless the
/// program was built before: see `write_rust`.
pub fn build(path: &str, source: &str, work: &Path, out: &Path, optimize: bool) -> Result<Built, BuildError> {
    toolchain::look_ahead();
    if optimize {
        return build_release(path, source, work, out, &Release::default());
    }

    build_translated(translate(path, source, CratesFor::Elsewhere)?, work, out, None)
}

/// The same as `build`, but `rustc` compiles only what changed since the last time.
pub fn build_changes(path: &str, source: &str, work: &Path, out: &Path) -> Result<Built, BuildError> {
    toolchain::look_ahead();
    build_with(translate(path, source, CratesFor::Elsewhere)?, None, work, out, None, Last::Of(Path::new(path)), true)
}

/// The same for a program of any size, for tests. What it keeps goes into the folder `kept`.
pub fn build_changes_in(kept: &Path, path: &str, source: &str, work: &Path, out: &Path) -> Result<Built, BuildError> {
    build_with(
        translate(path, source, CratesFor::Elsewhere)?,
        None,
        work,
        out,
        None,
        Last::In(kept, Path::new(path)),
        false,
    )
}

/// The same, for a program that has to be fast.
pub fn build_release(
    path: &str,
    source: &str,
    work: &Path,
    out: &Path,
    release: &Release,
) -> Result<Built, BuildError> {
    toolchain::look_ahead();
    let release = release.for_program(Path::new(path)).map_err(BuildError::Tool)?;
    build_translated(translate(path, source, release.crates())?, work, out, Some(&release))
}

/// Build a program for `nozomi run`, unless an earlier run did. Gives the path
/// of the program, which is in `work` when it can't be kept.
pub fn build_to_run(path: &str, source: &str, work: &Path) -> Result<PathBuf, BuildError> {
    toolchain::look_ahead();
    build_and_keep(translate(path, source, CratesFor::Run)?, path, work)
}

/// The tests of a program, and a program that runs the one whose number it is
/// given.
pub fn build_tests(path: &str, source: &str, work: &Path) -> Result<(PathBuf, Vec<Test>, Sources), BuildError> {
    toolchain::look_ahead();
    let mut t = translate_tests(path, source)?;
    let (tests, sources) = (std::mem::take(&mut t.file.tests), t.sources.clone());
    Ok((build_and_keep(t, path, work)?, tests, sources))
}

/// The same as `build`, for a program that runs tests.
pub fn build_tests_in(path: &str, source: &str, work: &Path) -> Result<Built, BuildError> {
    let t = translate_tests(path, source)?;
    build_translated(t, work, &work.join("program"), None)
}

/// A debug build: `rustc` compiles only what changed since the last one.
fn build_and_keep(t: Translated, path: &str, work: &Path) -> Result<PathBuf, BuildError> {
    let last = Last::Of(Path::new(path));
    let rust = print_for(&t, last.division(), &HashSet::new(), true);
    let place = kept::place_for(&rust.identity(), &Options::debug(), &toolchain(t.uses_rust)?.version, &t.crates);

    if kept::is_there(&place) {
        return Ok(place);
    }

    // With this name, `kept::is_there` finds its lines.
    let program = work.join(place.file_name().unwrap_or_default());
    let built = build_with(t, Some(rust), work, &program, None, last, false)?;
    kept::lines_are_in(&built.pieces, &program);
    Ok(kept::keep(program, place))
}

/// The Rust that compiles this program.
fn toolchain(uses_rust: bool) -> Result<Rust, BuildError> {
    let needs = if uses_rust { Needs::Crates } else { Needs::Rustc };
    toolchain::find(needs).map_err(BuildError::Tool)
}

fn build_translated(t: Translated, work: &Path, out: &Path, release: Option<&Release>) -> Result<Built, BuildError> {
    build_with(t, None, work, out, release, Last::Nothing, true)
}

/// The last build of a program, which helps with this one.
#[derive(Clone, Copy)]
enum Last<'a> {
    Nothing,
    /// The one of this file.
    Of(&'a Path),
    /// The one in this folder, for tests. Even a small program has each kind of piece.
    In(&'a Path, &'a Path),
}

impl Last<'_> {
    /// Whether the program is compiled in pieces, so that some can be used again, and in which.
    fn division(&self) -> Option<Division> {
        match self {
            Last::Nothing => None,
            Last::Of(_) => Some(Division::USUAL),
            Last::In(..) => Some(Division::SMALL),
        }
    }
}

fn print_for(
    t: &Translated,
    division: Option<Division>,
    copied: &HashSet<Span>,
    has_values: bool,
) -> crate::rust::Output {
    step("print", || match division {
        Some(division) => print_apart(&t.program, &t.sources, copied, division),
        None => print_with_lines(&t.program, &t.sources, copied, has_values),
    })
}

/// `printed` is the Rust code of the program, if it is there already.
fn build_with(
    t: Translated,
    printed: Option<crate::rust::Output>,
    work: &Path,
    out: &Path,
    release: Option<&Release>,
    last: Last,
    use_cache: bool,
) -> Result<Built, BuildError> {
    let mut copied = HashSet::new();
    let mut division = last.division();
    let mut pieces = Vec::new();
    // `rustc` says its version meanwhile.
    let rust = printed.unwrap_or_else(|| print_for(&t, division, &copied, release.is_none()));
    let toolchain = toolchain(t.uses_rust)?;
    let options = match release {
        Some(release) => release.options(&toolchain).map_err(BuildError::Tool)?,
        None => Options::debug(),
    };
    let is_pgo = release.and_then(|r| r.pgo.as_ref()).is_some();
    let cache_place = if use_cache && !is_pgo {
        let place = kept::place_for(&rust.identity(), &options, &toolchain.version, &t.crates);

        if kept::is_there(&place) {
            if !kept::same_file(out, &place) {
                kept::copy_to(&place, out).map_err(|e| BuildError::Tool(format!("cannot write the program: {e}")))?;
            }

            let (uses_crates, uses_c) = (!t.crates.crates.is_empty(), !t.crates.c.is_empty());
            let Translated { sources, file, warnings, .. } = t;
            let (tests, library) = (file.tests, file.library);
            return Ok(Built { tests, rust, sources, library, uses_crates, uses_c, warnings, pieces });
        }

        Some(place)
    } else {
        None
    };

    let build_out = match &cache_place {
        Some(place) => work.join(place.file_name().unwrap_or_default()),
        None => out.to_path_buf(),
    };

    let mut printed = Some(rust);

    loop {
        let rust = printed.take().unwrap_or_else(|| print_for(&t, division, &copied, release.is_none()));
        let crates = &t.crates;
        let compile =
            |options: &Options, out: &Path| compile(&rust, &toolchain, crates, work, &Goal::Program(out, options));
        let last = || {
            let rustc = rustc_number(&toolchain.version)?.1;

            match last {
                Last::Nothing => None,
                Last::Of(program) => LastBuild::of(program, rust.source.len(), rustc),
                Last::In(folder, program) => LastBuild::in_folder(folder, program, rust.source.len(), rustc),
            }
        };

        let (mut errors, borrowed) = match release.and_then(|r| r.pgo.as_ref()) {
            None if division.is_some() => {
                let _ = std::fs::create_dir_all(work);

                match last().and_then(|last| compile_pieces(&rust, &toolchain, crates, &options, &last, &build_out)) {
                    Some((found, made)) => {
                        pieces = made;
                        found
                    }
                    // What is kept is of no use, so it is built without it.
                    None => {
                        division = None;
                        continue;
                    }
                }
            }
            None => compile(&options, &build_out)?,
            Some(args) => {
                let lesson = Lesson::new(args, &toolchain, work).map_err(BuildError::Tool)?;
                let counting = compile(&lesson.counting(&options), &lesson.program())?;

                if counting.0.is_empty() {
                    compile(&lesson.learn(&options).map_err(BuildError::Tool)?, &build_out)?
                } else {
                    counting
                }
            }
        };

        if errors.is_empty() {
            if let Some(place) = cache_place {
                kept::lines_are_in(&pieces, &build_out);
                let kept_path = kept::keep(build_out, place);
                kept::copy_to(&kept_path, out)
                    .map_err(|e| BuildError::Tool(format!("cannot write the program: {e}")))?;
            }

            let (uses_crates, uses_c) = (!crates.crates.is_empty(), !crates.c.is_empty());
            let Translated { sources, file, warnings, .. } = t;
            let (tests, library) = (file.tests, file.library);
            return Ok(Built { tests, rust, sources, library, uses_crates, uses_c, warnings, pieces });
        }

        let in_way = in_way(&rust, &borrowed);

        if in_way.is_empty() {
            errors.sort_by_key(|e| e.span.start);
            return Err(BuildError::Program(errors, t.sources));
        }

        copied.extend(in_way);
    }
}

/// What Rust lends where something is `borrowed` for too long. With a copy of it, the
/// program may be fine.
fn in_way(rust: &crate::rust::Output, borrowed: &[Span]) -> Vec<Span> {
    let is_in_way = |s: &Span| borrowed.iter().any(|b| b.start < s.end && s.start < b.end);
    rust.lent.iter().filter(|(s, _)| is_in_way(s)).map(|l| l.1.clone()).collect()
}

/// The code of a crate for Rust, which `print` makes with some values copied. `rustc` has
/// checked it.
pub(crate) fn checked_crate(
    t: &Translated,
    print: impl Fn(&HashSet<Span>) -> crate::rust::Output,
    work: &Path,
) -> Result<crate::rust::Output, BuildError> {
    compiled(t, print, work, &Goal::Library)
}

/// Two libraries that C code uses can't have the same name for Rust, and none can be `core`.
fn crate_for_c(name: &str) -> String {
    format!("{name}_for_c")
}

/// A library that C code can use, as `libpricing.a` and as a shared one. Gives the file that
/// was made in the folder `work`, and the name for each.
pub(crate) fn c_library(
    t: &Translated,
    print: impl Fn(&HashSet<Span>) -> crate::rust::Output,
    work: &Path,
    name: &str,
) -> Result<Vec<(PathBuf, String)>, BuildError> {
    compiled(t, print, work, &Goal::ForC(name))?;
    let shared = if cfg!(target_os = "macos") { "dylib" } else { "so" };
    let made = |end: &str| (work.join(format!("lib{}.{end}", crate_for_c(name))), format!("lib{name}.{end}"));
    Ok(["a", shared].map(made).into())
}

fn compiled(
    t: &Translated,
    print: impl Fn(&HashSet<Span>) -> crate::rust::Output,
    work: &Path,
    goal: &Goal,
) -> Result<crate::rust::Output, BuildError> {
    let mut copied = HashSet::new();

    loop {
        let rust = print(&copied);
        let toolchain = toolchain(t.uses_rust)?;
        let (mut errors, borrowed) = compile(&rust, &toolchain, &t.crates, work, goal)?;

        if errors.is_empty() {
            return Ok(rust);
        }

        let in_way = in_way(&rust, &borrowed);

        if in_way.is_empty() {
            errors.sort_by_key(|e| e.span.start);
            return Err(BuildError::Program(errors, t.sources.clone()));
        }

        copied.extend(in_way);
    }
}

/// The mistakes that `rustc` found, and the parts of the Rust source where something is borrowed
/// for too long.
type Found = (Vec<CheckError>, Vec<Span>);

/// What `rustc` is to make.
enum Goal<'a> {
    Program(&'a Path, &'a Options),
    /// A release build whose line numbers aren't kept for later runs.
    ToRead(&'a Path, &'a Release),
    /// Nothing: it only looks for errors.
    Library,
    /// Both libraries with this name.
    ForC(&'a str),
}

/// Writes the generated Rust into `work`, as `main.rs` and the files of its parts. `extra` comes
/// after the main one.
pub(crate) fn write_rust(rust: &crate::rust::Output, extra: &str, work: &Path) -> Result<(), BuildError> {
    let tool = |what: &str, e: std::io::Error| BuildError::Tool(format!("{what}: {e}"));
    std::fs::create_dir_all(work).map_err(|e| tool("cannot make the build folder", e))?;

    for (i, file) in rust.files().iter().enumerate() {
        for (name, text) in file.texts() {
            let text = if i == 0 && name == file.name { &format!("{text}{extra}") } else { text };
            std::fs::write(work.join(name), text).map_err(|e| tool("cannot write the generated Rust", e))?;
        }
    }

    Ok(())
}

/// A program with less Rust code than this, in bytes, gets `UNITS`. Without the part of the runtime
/// that is compiled already, `rustc` would make one unit of it. LLVM puts fewer functions into
/// their callers there: on an M4, 5 of 50 programs in `benches` needed 5 to 9% more instructions.
/// Larger ones have more units anyway.
const SMALL: usize = 90_000;
const UNITS: &str = "-Ccodegen-units=3";

/// Lets the program use the compiled part of the runtime, if there can be one: with these options.
fn link_runtime(rust: &crate::rust::Output, options: &Options, toolchain: &Rust, work: &Path) -> Option<Vec<String>> {
    let mut files = rust.files();
    let RustFile { name, text, sheets, .. } = files.swap_remove(0);
    let main = crate::rust::Output::beside_runtime_crate(&text)?;
    // Without the lines that are only there for a debugger.
    let size = |text: &str| text.bytes().filter(|b| *b != b'\n').count();
    let others = files.iter().flat_map(|file| file.texts()).chain(sheets.iter().flat_map(|sheet| sheet.texts()));
    let others: usize = others.map(|(_, text)| size(text)).sum();
    let library = runtime_crate::compiled(toolchain, options, work)?;
    let mut found = vec![format!("--extern={}={}", runtime_crate::CRATE, library.display())];
    found.extend((main.len() + others < SMALL).then(|| UNITS.to_string()));
    std::fs::write(work.join(name), main + options.extra).ok()?;
    Some(found)
}

/// Instructions that do nothing in an object of their own, which the linker of a Mac puts first.
fn space_before(space: &str, toolchain: &Rust, work: &Path) -> Result<Vec<String>, String> {
    let [source, object, order] = ["space.rs", "space.o", "order"].map(|name| work.join(name));
    let written = std::fs::write(&source, space).and_then(|()| std::fs::write(&order, SPACE));
    written.map_err(|e| format!("cannot write what comes first in the program: {e}"))?;
    let mut rustc = toolchain.rustc();
    rustc.args(["--edition=2024", "--crate-type=lib", "--crate-name=nozomi_space", "--emit=obj", "-Cpanic=abort"]);
    let made = rustc.arg("-o").arg(&object).arg(&source).output();
    let made = made.map_err(|e| format!("cannot run `rustc`, which `nozomi build` needs: {e}"))?;

    if !made.status.success() {
        return Err(format!("`rustc` failed for what comes first:\n{}", String::from_utf8_lossy(&made.stderr)));
    }

    let order = format!("-Clink-arg=-Wl,-order_file,{}", order.display());
    Ok(vec![format!("-Clink-arg={}", object.display()), order])
}

/// Run `rustc`. Its errors come back as Nozomi's, with the parts of the Rust
/// source where something is borrowed for too long.
fn compile(
    rust: &crate::rust::Output,
    toolchain: &Rust,
    libraries: &Libraries,
    work: &Path,
    goal: &Goal,
) -> Result<Found, BuildError> {
    let tool = |what: &str, e: std::io::Error| BuildError::Tool(format!("{what}: {e}"));
    let options = match goal {
        Goal::Program(_, options) => (*options).clone(),
        Goal::ToRead(_, release) => release.options(toolchain).map_err(BuildError::Tool)?,
        Goal::Library => Options { flags: Vec::new(), extra: "", place: 0 },
        // It can be for other computers too, so there are no parts of a newer processor.
        Goal::ForC(_) => {
            Options { flags: vec!["-Copt-level=3".into(), "-Cstrip=debuginfo".into()], extra: "", place: 0 }
        }
    };
    write_rust(rust, options.extra, work)?;
    let mut found = match options.space() {
        Some(space) => space_before(&space, toolchain, work).map_err(BuildError::Tool)?,
        None => Vec::new(),
    };

    // `asm` shows exactly what a program has.
    if let Goal::Program(..) | Goal::ToRead(..) = goal {
        found.extend(link_runtime(rust, &options, toolchain, work).into_iter().flatten());
    }

    for (name, file) in &libraries.crates {
        found.extend(["--extern".to_string(), format!("{name}={}", file.display())]);
    }

    found.extend(libraries.folders.iter().map(|f| format!("-Ldependency={}", f.display())));
    found.extend(libraries.native.iter().cloned());
    let mut rustc = toolchain.rustc();
    let name = if let Goal::ForC(name) = goal { crate_for_c(name) } else { CRATE.to_string() };
    rustc.args(["--edition=2024", "--error-format=json", "--crate-name", &name]);
    rustc.arg("-Cpanic=abort").args(&options.flags);
    let (mut made, mut _held) = (PathBuf::new(), None);

    if !matches!(goal, Goal::Library | Goal::ForC(_)) {
        // A crash shows the calls that led to it.
        if !options.flags.iter().any(|flag| flag.starts_with("-Cdebuginfo")) {
            rustc.arg("-Cdebuginfo=line-tables-only");
        }

        // This index of addresses can claim too many for a joined crate. Rust's
        // backtrace then names the wrong file, and without it the right one.
        rustc.arg("-Cllvm-args=-generate-arange-section=false");
        rust.files().iter().for_each(|file| _ = rustc.args(file.names_for_rustc(work)));

        if !cfg!(target_os = "macos") || rust.is_divided() {
            // A Mac finds the calls in a single file without these, and is faster for it.
            rustc.arg("-Cforce-unwind-tables=yes");
        }
    }

    match goal {
        Goal::Program(out, ..) => {
            (made, _held) = kept::lines_beside(out, &rust.identity());

            if made != *out {
                rustc.arg("-Csplit-debuginfo=unpacked");
            }

            rustc.arg("-o").arg(&made);
        }
        Goal::ToRead(out, _) => {
            // `asm` reads these names. Older versions of `rustc` have others by default.
            rustc.arg("-Csymbol-mangling-version=v0").arg("-o").arg(out);
        }
        Goal::Library => {
            // The libraries that it uses are made this way too.
            rustc.args(["--crate-type=lib", "--emit=metadata", "--out-dir"]).arg(work);
        }
        Goal::ForC(name) => {
            rustc.args(["--crate-type=staticlib", "--crate-type=cdylib", "--out-dir"]).arg(work);
            // A program looks for the shared one by this name.
            rustc.arg(match cfg!(target_os = "macos") {
                true => format!("-Clink-arg=-Wl,-install_name,@rpath/lib{name}.dylib"),
                false => format!("-Clink-arg=-Wl,-soname,lib{name}.so"),
            });
        }
    }

    rustc.args(found).envs(libraries.package.iter().cloned()).arg(work.join(&rust.files[0].0));
    let result =
        step("rustc", || rustc.output()).map_err(|e| tool("cannot run `rustc`, which `nozomi build` needs", e))?;

    if result.status.success() {
        if let Goal::Program(out, ..) = goal {
            kept::put(&made, out).map_err(|e| tool("cannot write the program", e))?;
        }

        return Ok((vec![], vec![]));
    }

    mistakes(rust, &String::from_utf8_lossy(&result.stderr), work, toolchain)
}

/// The same as `compile`, for a program in pieces. `None` if the last build can't help.
fn compile_pieces(
    rust: &crate::rust::Output,
    toolchain: &Rust,
    libraries: &Libraries,
    options: &Options,
    last: &LastBuild,
    out: &Path,
) -> Option<(Found, Vec<PathBuf>)> {
    let (code, compiled, runtimes) = (last.code(), last.compiled(), LastBuild::runtimes());
    let pieces = Pieces { rust, toolchain, libraries, options, code, compiled, runtimes };
    let made = last.program(out);

    let found = match step("rustc", || pieces.build(&made)) {
        Ok(pieces) => kept::rename(&made, out).is_ok().then(|| ((vec![], vec![]), pieces)),
        Err(Failed::Rustc(text)) => mistakes(rust, &text, &last.code(), toolchain).ok().map(|found| (found, vec![])),
        Err(Failed::Kept) => None,
    };
    // Rust code that doesn't compile may only be wrong in pieces.
    let found = found.filter(|((errors, _), _)| !errors.iter().any(|e| ["backend", "rust-crate"].contains(&&*e.code)));

    if found.is_none() {
        last.forget();
    }

    found
}

/// What `rustc` says about the code in the folder `work`, as mistakes in the program, and the
/// parts of the Rust source where something is borrowed for too long.
fn mistakes(rust: &crate::rust::Output, text: &str, work: &Path, toolchain: &Rust) -> Result<Found, BuildError> {
    let (mut errors, mut borrowed) = (Vec::new(), Vec::new());
    let files = rust.files();
    // `extern location for serde does not exist`
    let mut without_place = String::new();

    for line in text.lines() {
        let Some(d) = crate::json::parse(line) else { continue };

        if d.get("level").and_then(|l| l.str()) != Some("error") {
            continue;
        }

        let spans = d.get("spans").map(|s| s.items()).unwrap_or_default();
        let range = |mut s: &crate::json::Json| {
            // What a macro of a crate wrote is where that macro was used.
            loop {
                let file = s.get("file_name")?.str()?;
                let name = Path::new(file).strip_prefix(work).ok().and_then(Path::to_str).unwrap_or(file);
                let at = |key: &str| in_source(&files, name, s.get(key)?.number()? as usize);

                match at("byte_start").zip(at("byte_end")) {
                    Some((start, end)) => break Some(start..end),
                    None => s = s.get("expansion")?.get("span")?,
                }
            }
        };
        let Some(primary) = spans.iter().find(|s| s.get("is_primary").is_some_and(|p| p.is_true())) else {
            let message = d.get("message").and_then(|m| m.str()).unwrap_or("");

            if !message.starts_with("aborting due to") {
                without_place.push_str(&format!("\n{message}"));
            }

            continue;
        };
        let primary = range(primary).unwrap_or(0..0);
        let others: Vec<_> =
            spans.iter().filter_map(|s| Some((range(s)?, s.get("label")?.str()?.to_string()))).collect();
        let code = d.get("code").and_then(|c| c.get("code")).and_then(|c| c.str()).unwrap_or("");
        let message = d.get("message").and_then(|m| m.str()).unwrap_or("");

        if BORROWED.contains(&code) {
            // From where the borrow starts to where it is needed.
            let all = || others.iter().map(|o| &o.0).chain([&primary]);
            borrowed.extend(all().map(|s| s.start).min().zip(all().map(|s| s.end).max()).map(|(a, b)| a..b));
        }

        let e = translate_error(rust, code, message, &primary, &others);

        if !errors.iter().any(|o: &CheckError| o.span == e.span && o.code == e.code) {
            errors.push(e);
        }
    }

    let untested = toolchain.untested();
    let failed = |why: &str| {
        let line = untested.as_ref().map(|line| format!("\n{line}")).unwrap_or_default();
        BuildError::Tool(format!("`rustc` failed:\n{}{line}", why.trim_matches('\n')))
    };

    // The others may only be there because of this one.
    if !errors.is_empty() && !without_place.is_empty() {
        return Err(failed(&without_place));
    }

    // Without the derive of a wrong attribute, everything that needs it is wrong too.
    let is_in_attribute = |e: &CheckError| rust.attributes.contains(&e.span);

    if errors.iter().any(is_in_attribute) {
        errors.retain(is_in_attribute);
    }

    if errors.is_empty() {
        return Err(toolchain::missing_linker().map_or_else(|| failed(text), BuildError::Tool));
    }

    // The code is ours, so the program may be right.
    for e in errors.iter_mut().filter(|e| matches!(e.code, "backend" | "rust-crate")) {
        let helps: Vec<String> = e.help.take().into_iter().chain(untested.clone()).collect();
        e.help = (!helps.is_empty()).then(|| helps.join(". "));
    }

    Ok((errors, borrowed))
}

/// The oldest `rustc` that compiles what Nozomi makes: 1.85.
pub(crate) const OLDEST: u32 = 85;
/// The oldest one for Rust crates. They need an unstable part of `rustdoc`, which is different in
/// older versions.
pub(crate) const OLDEST_WITH_CRATES: u32 = 95;

/// The newest one that the tests passed with. `tests/with_rust.sh` tries another one.
pub(crate) const NEWEST_TESTED: u32 = 102;

/// The `1.95.0` that `rustc --version` says, and the 95 in it.
pub(crate) fn rustc_number(version: &str) -> Option<(&str, u32)> {
    let number = version.strip_prefix("rustc ")?.split([' ', '-']).next()?;
    Some((number, number.split('.').nth(1)?.parse().ok()?))
}
