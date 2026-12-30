//! What a function gets memory for: `nozomi why alloc`.
//!
//! A call counts if the function it calls can get to a place that asks for memory. The library's
//! Vector, String and Map are Nozomi too, so that is known for them as for any other function.

use super::{text, walk, Found, Node};
use crate::core::{has_any_part, is_on_all_cores, DynType, Expr, Function, Iter, Kind, Program, Stmt, Ty, TypeKind};
use crate::link::Sources;
use crate::rust::{extended_by_steps, pushed_parts, reuse};
use crate::rust_crates::{RustTy, Text};
use nozomi_syntax::table::{HashMap, HashSet, New};

/// The functions that can get memory.
#[derive(Default)]
pub(super) struct Allocating {
    always: HashSet<String>,
    /// Only for some types: they copy a value of a type parameter.
    copying: HashSet<String>,
    /// They get as much as their only parameter says, so nothing for a 0: `Vector.with_capacity`.
    by_size: HashSet<String>,
}

impl Allocating {
    pub(super) fn of(program: &Program) -> Allocating {
        let mut all = Allocating::with(program, HashSet::new());

        loop {
            let is_new = |f: &&Function| !all.by_size.contains(&f.name) && all.is_by_size(f, program);
            let more: Vec<String> = program.fns.iter().filter(is_new).map(|f| f.name.clone()).collect();

            if more.is_empty() {
                return Allocating::with(program, all.by_size);
            }

            all.by_size.extend(more);
        }
    }

    fn with(program: &Program, by_size: HashSet<String>) -> Allocating {
        let mut found = Allocating { by_size, ..Allocating::default() };
        let mut callers: HashMap<String, Vec<String>> = HashMap::new();
        let (mut always, mut copying) = (Vec::new(), Vec::new());

        for f in program.fns.iter() {
            let mut body = f.body.clone();
            let mut places = Places::new(&body, program);

            walk(&mut body, false, &mut |node, _| {
                for name in found.called(&node, program) {
                    callers.entry(name).or_default().push(f.name.clone());
                }

                let copies = |e: &Expr| matches!(e.kind, Kind::Std("clone", _)) && has_open_type(&e.ty);
                let is_copy = matches!(&node, Node::Expr(e) if copies(e));

                if places.reason(&node).is_some() && !is_for_an_error(&node) {
                    always.push(f.name.clone());
                } else if is_copy {
                    copying.push(f.name.clone());
                }
            });
        }

        for (left, all) in [(&mut always, &mut found.always), (&mut copying, &mut found.copying)] {
            while let Some(name) = left.pop() {
                if all.insert(name.clone()) {
                    left.extend(callers.get(&name).into_iter().flatten().cloned());
                }
            }
        }

        found
    }

    fn is_by_size(&self, f: &Function, program: &Program) -> bool {
        let [(size, _)] = &f.params[..] else { return false };
        let mut body = f.body.clone();
        let mut places = Places::new(&body, program);
        let (mut asks, mut only) = (false, true);

        walk(&mut body, false, &mut |node, _| {
            let is_size = |xs: &[Expr]| match xs {
                [Expr { kind: Kind::Copy(x), .. }] => matches!(&x.kind, Kind::Local(x) if x == size),
                _ => false,
            };
            let passes_it_on = match &node {
                Node::Expr(Expr { kind: Kind::Std("alloc", xs), .. }) => is_size(xs),
                Node::Expr(Expr { kind: Kind::Call(name, xs), .. }) => self.by_size.contains(name) && is_size(xs),
                _ => false,
            };
            let gets_memory = places.reason(&node).is_some() || of_call(&node, self, program).is_some();

            asks |= passes_it_on;
            only &= passes_it_on || !gets_memory;
        });

        asks && only
    }

    /// `Vector.with_capacity 0`
    fn is_empty(&self, name: &str, xs: &[Expr]) -> bool {
        self.by_size.contains(name) && matches!(xs, [Expr { kind: Kind::Int(n), .. }] if n.to_string() == "0")
    }

    /// The functions that run because of this node itself.
    fn called(&self, node: &Node, program: &Program) -> Vec<String> {
        match node {
            Node::Stmt(Stmt::For { iter: Iter::User(_, next), .. }) => vec![next.clone()],
            Node::Expr(Expr { kind: Kind::Call(name, xs), .. }) if !self.is_empty(name, xs) => vec![name.clone()],
            // It can be the method of any type that becomes this `dyn`.
            Node::Expr(Expr { kind: Kind::Dispatch(name, _), .. }) => {
                let of = |d: &DynType| {
                    let at = d.methods.iter().position(|m| m.name == *name);
                    at.map(|at| d.impls.iter().filter_map(|i| i.1.get(at)).map(|m| m.0.clone()).collect::<Vec<_>>())
                };
                program.dyns.iter().filter_map(of).flatten().collect()
            }
            _ => Vec::new(),
        }
    }
}

pub(super) fn find(f: &Function, all: &Allocating, sources: &Sources, program: &Program) -> Vec<Found> {
    let mut body = f.body.clone();
    let mut places = Places::new(&body, program);
    let mut found = Vec::new();

    walk(&mut body, false, &mut |node, in_loop| {
        let why = places.reason(&node).or_else(|| of_call(&node, all, program));
        let at = match &node {
            Node::Expr(e) => &e.span,
            Node::Stmt(Stmt::For { iter: Iter::User(x, _), .. }) => &x.span,
            Node::Stmt(Stmt::For { iter: Iter::Rust(x, _), .. }) => &x.span,
            Node::Stmt(_) => return,
        };

        if let Some(mut why) = why {
            if !f.span.contains(&at.start) {
                why += ", since a `const` is made again where it is used";
            }

            let what = format!("`{}`", text(sources, at));
            found.push(Found { sign: "", at: at.clone(), in_loop, what, why });
        }
    });

    found
}

/// Why a call gets memory, if the function that it calls can.
fn of_call(node: &Node, all: &Allocating, program: &Program) -> Option<String> {
    let of = |name: &str| program.fns.get(name).and_then(|f| f.written.as_deref());

    if let Node::Stmt(Stmt::For { iter: Iter::User(_, next), .. }) = node {
        let name = of(next).unwrap_or("next");
        return all.always.contains(next).then(|| format!("each round calls `{name}`, which can get memory"));
    }

    let Node::Expr(Expr { kind: Kind::Call(name, xs), ty, .. }) = node else { return None };

    if all.is_empty(name, xs) || !(all.always.contains(name) || all.copying.contains(name) && owns(program, ty)) {
        return None;
    }

    if let Some(name) = of(name) {
        return Some(format!("it calls `{name}`: `nozomi why alloc {name}` shows what that gets memory for"));
    }

    Some(match xs.first() {
        Some(Expr { ty: Ty::RefMut(_), .. }) => "it gets more memory when there is no room left".into(),
        _ if owns(program, ty) => format!("it makes a new `{ty}`"),
        _ => "it can get memory".into(),
    })
}

/// Finds the places that get memory themselves.
struct Places<'a> {
    program: &'a Program,
    /// Parts that the build writes in another way, which needs no memory of its own.
    free: HashSet<*const Expr>,
}

impl<'a> Places<'a> {
    fn new(body: &Expr, program: &'a Program) -> Self {
        // A value that gets the box of another one.
        let free = reuse::find(body, program).refilled.into_keys().collect();
        Places { program, free }
    }

    fn reason(&mut self, node: &Node) -> Option<String> {
        let e = match node {
            Node::Expr(e) => *e,
            // `for x in [a, b]`
            Node::Stmt(Stmt::For { iter: Iter::Items(x), .. }) => {
                self.free(x);
                return None;
            }
            Node::Stmt(Stmt::For { iter: Iter::Rust(_, item), .. }) => {
                return copied_text(item, false).map(|copy| format!("in each round, {copy}"));
            }
            Node::Stmt(_) => return None,
        };

        if self.free.contains(&std::ptr::from_ref(e)) {
            return None;
        }

        let ty = e.ty.strip();
        let new = || Some(format!("it makes a new `{ty}`"));

        match &e.kind {
            Kind::Vector(xs) if !xs.is_empty() => new(),
            Kind::Format(_) => Some("it puts a new text together".into()),
            Kind::Struct(_) | Kind::Variant(..) if self.has_box(e) => {
                Some(format!("a `{ty}` can have another one in it, so its fields are in memory of their own"))
            }
            Kind::Call(name, xs) => {
                if pushed_parts(name, xs).is_some() || extended_by_steps(name, xs).is_some() {
                    // What stands behind the borrow is written into the first one.
                    if let Kind::Ref(more) | Kind::RefMut(more) = &xs[1].kind {
                        self.free(more);
                    }
                }

                self.future(e)
            }
            Kind::Await(x) => {
                self.free(x);
                None
            }
            Kind::Scope(..) | Kind::Keeping(..) => self.future(e),
            Kind::Rust(f, _) => Some(match copied_text(&f.ret, false) {
                Some(copy) => format!("{copy}, and Nozomi doesn't see whether the Rust code gets memory too"),
                None => "this is Rust code, and Nozomi doesn't see whether it gets memory".into(),
            }),
            Kind::FromRust(t, _) => copied_text(t, false),
            Kind::Std(name, xs) => self.of_std(name, xs, e),
            _ => None,
        }
    }

    fn of_std(&mut self, name: &str, xs: &[Expr], e: &Expr) -> Option<String> {
        let ty = e.ty.strip();

        // They write into a text that is there.
        if let ("string.write" | "print" | "eprint", Some(Expr { kind: Kind::Ref(x), .. })) = (name, xs.last()) {
            self.free(x);
        }

        if name.starts_with("tasks.") {
            xs.iter().for_each(|x| self.free(x));
        }

        let why = match name {
            "alloc" | "alloc_filled" | "resize" => "it asks for memory",
            "clone" if !owns(self.program, ty) => return None,
            "clone" => return Some(format!("it makes a copy of a `{ty}`, with all that is in it")),
            "function.store" => "a function that is kept needs memory for what it uses",
            "string.write" | "vector.append" | "vector.insert" | "vector.grow" => {
                "it gets more memory when there is no room left"
            }
            "vector.sort" | "vector.sort_by" | "vector.sort_by_lent" | "vector.sort_with" | "vector.sort_numbers" => {
                "a long list needs memory while it is sorted"
            }
            _ if is_on_all_cores(name) => "a long list needs memory for a second one while it is sorted",
            "steps.chunks" | "steps.windows" | "steps.chunk_by" => "it makes a new list for each part",
            "steps.reversed_later" => "it keeps the items of the steps before it, to start at the last one",
            "lock.new" | "waiters.new" | "core.waiter" => "a lock has memory of its own",
            "tasks.spawn" | "tasks.spawn_fallible" | "tasks.spawn_isolated" => "a task has memory of its own",
            // The text goes straight to the output.
            "print" if *xs[0].ty.strip() == Ty::Str && !is_text_with_holes(&xs[0]) => return None,
            "print" | "eprint" => "it puts the line together before it prints it",
            _ if FAILING.contains(&name) => "it makes a text if this fails, for the error",
            _ if self.is_future(e) => return self.future(e),
            _ if makes_new(name) && owns(self.program, &e.ty) => return Some(format!("it makes a new `{ty}`")),
            _ => return None,
        };
        Some(why.into())
    }

    fn free(&mut self, e: &Expr) {
        self.free.insert(std::ptr::from_ref(e));
    }

    fn is_future(&self, e: &Expr) -> bool {
        matches!(e.ty, Ty::Future(_))
            && match &e.kind {
                Kind::Call(name, _) => self.program.fns.get(name).is_some_and(|f| f.is_async),
                Kind::Std(..) | Kind::Keeping(..) | Kind::Scope(..) => true,
                _ => false,
            }
    }

    fn future(&self, e: &Expr) -> Option<String> {
        self.is_future(e).then(|| "a future that isn't awaited right here has memory of its own".into())
    }

    /// Is this a value whose fields are in a box?
    fn has_box(&self, e: &Expr) -> bool {
        match (self.program.types.get(e.ty.strip()).map(|t| &t.kind), &e.kind) {
            (Some(TypeKind::Struct(fields)), Kind::Struct(_)) => fields.iter().any(|f| f.boxed),
            (Some(TypeKind::Enum(all)), Kind::Variant(name, _)) => {
                all.iter().filter(|v| v.name == *name).any(|v| v.fields.iter().any(|f| f.boxed))
            }
            _ => false,
        }
    }
}

/// What Rust still has is copied into a `String`. `is_lent`: the value is behind a `&`.
fn copied_text(t: &RustTy, is_lent: bool) -> Option<String> {
    let copied = |kind: &str| Some(format!("the text of a `{kind}` is copied into a `String`"));

    match t {
        RustTy::Ref(_, t) => copied_text(t, true),
        RustTy::Text(Text::Path | Text::PathBuf) if is_lent => copied("&Path"),
        RustTy::Text(Text::OsStr | Text::OsString) if is_lent => copied("&OsStr"),
        RustTy::Text(Text::Cow) if is_lent => copied("&Cow<str>"),
        RustTy::Text(Text::Cow) => copied("Cow<str>").map(|text| text + " if it is only borrowed"),
        // It stays Rust's own.
        RustTy::Named(..) | RustTy::Fn(..) => None,
        _ => t.parts().into_iter().find_map(|t| copied_text(t, is_lent)),
    }
}

/// They only get memory when they fail.
const FAILING: [&str; 4] = ["string.parse", "string.parse_base", "int.try_from", "char.try_from"];

fn is_for_an_error(node: &Node) -> bool {
    matches!(node, Node::Expr(Expr { kind: Kind::Std(name, _), .. }) if FAILING.contains(name))
}

fn is_text_with_holes(e: &Expr) -> bool {
    matches!(&e.kind, Kind::Ref(x) if matches!(x.kind, Kind::Format(_)))
}

/// The functions of the runtime that give what they make, and not something they were given.
fn makes_new(name: &str) -> bool {
    let (of, function) = name.split_once('.').unwrap_or((name, ""));
    let makes = [
        "collect",
        "join",
        "partition",
        "partition_copied",
        "unzip",
        "top_by",
        "top_by_lent",
        "top_by_copied",
        "top_values",
        "slice",
        "slice_from",
        "split_off",
        "lower",
        "upper",
        "from_utf8",
        "to_le_bytes",
        "to_be_bytes",
    ];
    matches!(of, "env" | "fs" | "io" | "net" | "process" | "running") || of != "char" && makes.contains(&function)
}

/// Does a value of this type have memory that is its own?
fn owns(program: &Program, ty: &Ty) -> bool {
    let is_own = |t: &Ty| matches!(t, Ty::Str | Ty::Error | Ty::Vector(_) | Ty::Map(..) | Ty::Stored(_));
    has_any_part(program, ty, &is_own, &mut Vec::new())
}

fn has_open_type(ty: &Ty) -> bool {
    has_any_part(&Program::default(), ty, &|t| matches!(t, Ty::Param(_)), &mut Vec::new())
}
