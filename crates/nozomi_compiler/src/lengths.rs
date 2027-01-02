//! The `5` of `[u32; 5]`. In the program such a list is a Vector, so the type holds only if each
//! value that goes there has five items, and if nothing adds one later. Where that can't be seen,
//! the type is an error, and a `Vector<u32>` is right.

use crate::ast::{self, ExprKind, Span, Type, VariantPayload};
use crate::check::CheckError;
use crate::core::{Expr, Function, Iter, Kind, Pat, Program, Stmt, Ty};
use crate::rust_crates::RustTy;
use nozomi_syntax::table::{HashMap, HashSet, New};

/// The methods of the library that change a list, and not how many items it has.
const KEEPS: [&str; 9] =
    ["fill", "par_sort", "par_sort_by", "par_sort_with", "reverse", "sort", "sort_by", "sort_with", "swap"];
/// Those that add or take whole items, whose own lengths stay.
const WITH_ITEMS: [&str; 13] = [
    "clear",
    "dedup",
    "extend",
    "insert",
    "last_mut",
    "pop",
    "push",
    "remove",
    "retain",
    "split_off",
    "swap_remove",
    "take",
    "truncate",
];

/// What a list in a `const` is where the program uses it.
const CONSTANT: &str = "constant.list";

/// Where a length is written, and the type of the items there.
type Written = (Span, String);

#[derive(Debug, Clone, PartialEq)]
enum Count {
    Number(usize),
    /// A `const` that the program works out, or a length that a crate gives a name.
    Name(String),
}

/// A type, as far as it has lengths in it.
#[derive(Debug, Clone)]
enum Shape {
    /// There is none in it, or nothing is known about them.
    Open,
    /// A list with the length it says and where that is written, and what its items are.
    List(Option<(Count, Option<Written>)>, Box<Shape>),
    Tuple(Vec<Shape>),
    /// The types in the brackets of another one: `Option<[u32; 2]>`.
    Of(Vec<Shape>),
}

impl Shape {
    fn has_length(&self) -> bool {
        match self {
            Shape::Open => false,
            Shape::List(count, item) => count.is_some() || item.has_length(),
            Shape::Tuple(parts) | Shape::Of(parts) => parts.iter().any(Shape::has_length),
        }
    }

    fn agrees(&self, other: &Shape) -> bool {
        match (self, other) {
            (Shape::List(a, x), Shape::List(b, y)) => {
                a.as_ref().map(|a| &a.0) == b.as_ref().map(|b| &b.0) && x.agrees(y)
            }
            (Shape::Tuple(a), Shape::Tuple(b)) | (Shape::Of(a), Shape::Of(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.agrees(b))
            }
            _ => !self.has_length() && !other.has_length(),
        }
    }

    /// What `last_mut` gives could change the length of an item.
    fn keeps_with_items(&self, method: &str) -> bool {
        match self {
            Shape::List(None, _) => method != "last_mut",
            Shape::List(Some(_), item) => method == "last_mut" && !item.has_length(),
            _ => matches!(method, "insert" | "remove" | "clear" | "take" | "retain"),
        }
    }

    /// This one, with the lengths of `other` where it has none.
    fn filled_by(self, other: Shape) -> Shape {
        match (self, other) {
            (Shape::Open, other) => other,
            (Shape::List(count, x), Shape::List(listed, y)) => Shape::List(count.or(listed), Box::new(x.filled_by(*y))),
            (Shape::Tuple(a), Shape::Tuple(b)) if a.len() == b.len() => {
                Shape::Tuple(a.into_iter().zip(b).map(|(a, b)| a.filled_by(b)).collect())
            }
            (Shape::Of(a), Shape::Of(b)) if a.len() == b.len() => {
                Shape::Of(a.into_iter().zip(b).map(|(a, b)| a.filled_by(b)).collect())
            }
            (this, _) => this,
        }
    }

    fn item(&self) -> Shape {
        if let Shape::List(_, item) = self {
            (**item).clone()
        } else {
            Shape::Open
        }
    }

    fn part(&self, i: usize) -> Shape {
        match self {
            Shape::Tuple(parts) | Shape::Of(parts) => parts.get(i).cloned().unwrap_or(Shape::Open),
            _ => Shape::Open,
        }
    }
}

/// What gets a value.
#[derive(Clone, Copy)]
enum To<'n> {
    Library(&'n str),
    Function(&'n str),
    Value,
}

/// The types of a function: its parameters, with the receiver first, and its result.
#[derive(Debug, Clone)]
struct Signature {
    params: Vec<Shape>,
    ret: Shape,
}

struct Lengths<'a> {
    program: &'a Program,
    /// By where each function starts.
    signatures: HashMap<usize, Signature>,
    /// The type of each `let` that has a length in it, by its value.
    lets: HashMap<(usize, usize), Shape>,
    /// The fields of each struct, and of each variant of an enum.
    fields: HashMap<(String, String), Vec<(String, Shape)>>,
    /// Each `const` by its name, with the part of the program that sees it.
    constants: HashMap<String, Vec<(Span, ast::Expr)>>,
    locals: HashMap<String, Shape>,
    /// The variables that the function around this changes.
    changed: HashSet<String>,
    /// What the function around this gives back.
    ret: Shape,
    errors: Vec<CheckError>,
}

/// Only a program that writes such a type has anything to check.
pub fn check<'a>(writes_length: bool, file: &'a ast::File, program: &'a Program) -> Vec<CheckError> {
    if !writes_length {
        return Vec::new();
    }

    let mut l = Lengths {
        program,
        signatures: HashMap::new(),
        lets: HashMap::new(),
        fields: HashMap::new(),
        constants: HashMap::new(),
        locals: HashMap::new(),
        changed: HashSet::new(),
        ret: Shape::Open,
        errors: Vec::new(),
    };

    l.read(file);

    for part in std::iter::once(program).chain(program.unused.as_deref()) {
        l.program = part;
        let is_library = |f: &Function| file.library.iter().any(|part| part.contains(&f.span.start));
        part.fns.iter().filter(|f| !is_library(f)).for_each(|f| l.function(f));
    }

    for (ty, x) in &program.typed_constants {
        let says = l.shape_of(ty);
        l.given(&says, x, To::Value);
    }

    l.errors.sort_by_key(|e| (e.span.start, e.span.end));
    l.errors.dedup_by(|a, b| a.span == b.span);
    l.errors
}

impl<'a> Lengths<'a> {
    fn read(&mut self, file: &ast::File) {
        for s in &file.items {
            self.read_constant(s, 0..usize::MAX);
        }

        // Every expression can be a block with a `let`, a `const` or a function in it.
        let mut items = file.items.clone();
        let mut inner = Vec::new();

        crate::link::each_expr::in_items(&mut items, &mut |e| {
            if let ExprKind::Block(stmts) = &e.kind {
                let is_read = |s: &&ast::Stmt| {
                    matches!(s, ast::Stmt::Let { .. } | ast::Stmt::Const { .. } | ast::Stmt::Fns { .. })
                };
                inner.extend(stmts.iter().filter(is_read).map(|s| (s.clone(), e.span.clone())));
            }
        });

        // It is known from its own end on: in `const N = N + 1`, the other `N` is one from further out.
        for (s, around) in &inner {
            if let ast::Stmt::Const { span, .. } = s {
                self.read_constant(s, span.end..around.end);
            }
        }

        for (s, _) in &inner {
            match s {
                ast::Stmt::Fns { fns, .. } => fns.iter().for_each(|f| self.read_function(f, &[])),
                s => self.read_let(s),
            }
        }

        let traits = file.items.iter().filter_map(|s| if let ast::Stmt::Trait(t) = s { Some(t) } else { None });
        let traits: HashMap<&str, &ast::TraitDef> = traits.map(|t| (t.name.as_str(), t)).collect();
        file.items.iter().for_each(|s| self.read_item(s, &traits));
    }

    fn read_constant(&mut self, s: &ast::Stmt, seen_in: Span) {
        if let ast::Stmt::Const { name, value, .. } = s {
            self.constants.entry(name.clone()).or_default().push((seen_in, value.clone()));
        }
    }

    /// The length that `e` says, if it only takes numbers and constants to work it out.
    fn number(&self, e: &ast::Expr) -> Option<usize> {
        match &e.kind {
            ExprKind::Int(n, _) => usize::try_from(*n).ok(),
            ExprKind::Name(n) => {
                let all = self.constants.get(n)?.iter().filter(|(seen_in, _)| seen_in.contains(&e.span.start));
                self.number(&all.min_by_key(|(seen_in, _)| seen_in.len())?.1)
            }
            ExprKind::Binary(op, a, b) => {
                let (a, b) = (self.number(a)?, self.number(b)?);

                match op {
                    ast::BinOp::Add => a.checked_add(b),
                    ast::BinOp::Sub => a.checked_sub(b),
                    ast::BinOp::Mul => a.checked_mul(b),
                    ast::BinOp::Div => a.checked_div(b),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn read_item(&mut self, s: &ast::Stmt, traits: &HashMap<&str, &ast::TraitDef>) {
        match s {
            ast::Stmt::Fns { fns, .. } => fns.iter().for_each(|f| self.read_function(f, &[])),
            ast::Stmt::Impl(i) => {
                let of = match &i.trait_name {
                    Some(Type::Path { segments, .. }) => traits.get(segments.join(".").as_str()),
                    _ => None,
                };
                self.read_methods(&i.items, of.map_or(&[], |t| &t.items));
            }
            ast::Stmt::Trait(t) => self.read_methods(&t.items, &t.items),
            ast::Stmt::Struct(s) => self.read_fields(&s.name, "", &s.fields),
            ast::Stmt::Enum(e) => {
                for v in &e.variants {
                    match &v.payload {
                        VariantPayload::None => {}
                        VariantPayload::Tuple(types) => {
                            let fields: Vec<_> = types.iter().map(|t| (String::new(), t.clone())).collect();
                            self.read_fields(&e.name, &v.name, &fields);
                        }
                        VariantPayload::Record(fields) => self.read_fields(&e.name, &v.name, fields),
                    }
                }
            }
            _ => {}
        }
    }

    /// The methods in `items`. What the trait says of one holds for it too.
    fn read_methods(&mut self, items: &[ast::Stmt], of_trait: &[ast::Stmt]) {
        for s in items {
            if let ast::Stmt::Fns { fns, .. } = s {
                fns.iter().for_each(|f| self.read_function(f, of_trait));
            }
        }
    }

    fn read_function(&mut self, def: &ast::FnDef, of_trait: &[ast::Stmt]) {
        let val = of_trait.iter().find_map(|s| match s {
            ast::Stmt::Val(v) if v.name == def.name => Some(v),
            _ => None,
        });
        let mut params: Vec<Shape> = def.receiver.iter().map(|_| Shape::Open).collect();

        for (i, p) in def.params.iter().enumerate() {
            let listed = val.and_then(|v| v.params.get(i)).map(|p| &p.ty);
            params.push(self.shape_of_both(p.ty.as_ref(), listed));
        }

        let ret = self.shape_of_both(def.ret.as_ref(), val.map(|v| &v.ret));

        if ret.has_length() || params.iter().any(Shape::has_length) {
            self.signatures.insert(def.span.start, Signature { params, ret });
        }
    }

    /// A method can write `Vector<u32>` where its trait has a length. That says less, so the
    /// length of the trait holds.
    fn shape_of_both(&mut self, written: Option<&Type>, listed: Option<&Type>) -> Shape {
        let [written, listed] = [written, listed].map(|t| t.map(|t| self.shape_of(t)));

        if let (Some(written), Some(listed)) = (&written, &listed) {
            if let Some((at, _)) = first_length(written) {
                let errors = self.errors.len();
                self.same(listed, &written.clone().filled_by(listed.clone()), &at);

                // The trait says no length at all.
                if self.errors.len() == errors {
                    self.same(written, listed, &at);
                }
            }
        }

        written.unwrap_or(Shape::Open).filled_by(listed.unwrap_or(Shape::Open))
    }

    fn read_fields(&mut self, of: &str, variant: &str, fields: &[(String, Type)]) {
        let shapes: Vec<_> = fields.iter().map(|(name, t)| (name.clone(), self.shape_of(t))).collect();

        if shapes.iter().any(|(_, s)| s.has_length()) {
            self.fields.insert((of.to_string(), variant.to_string()), shapes);
        }
    }

    fn read_let(&mut self, s: &ast::Stmt) {
        if let ast::Stmt::Let { ty: Some(ty), value, .. } = s {
            let shape = self.shape_of(ty);

            if shape.has_length() {
                self.lets.insert((value.span.start, value.span.end), shape);
            }
        }
    }

    fn shape_of(&self, t: &Type) -> Shape {
        let all = |ts: &[Type]| ts.iter().map(|t| self.shape_of(t)).collect::<Vec<_>>();

        let shape = match t {
            Type::Ref { inner, .. } => return self.shape_of(inner),
            Type::Array { elem, len: Some(len) } => {
                let count = match (self.number(len), &len.kind) {
                    (Some(n), _) => Some(Count::Number(n)),
                    (None, ExprKind::Name(n)) => Some(Count::Name(n.clone())),
                    _ => None,
                };

                let written = (len.span.clone(), crate::print::ty(elem));
                Shape::List(count.map(|c| (c, Some(written))), Box::new(self.shape_of(elem)))
            }
            Type::Array { elem, .. } | Type::Slice(elem) => Shape::List(None, Box::new(self.shape_of(elem))),
            Type::Path { segments, args } if segments.len() == 1 && segments[0] == "Vector" && args.len() == 1 => {
                Shape::List(None, Box::new(self.shape_of(&args[0])))
            }
            Type::Path { args, .. } => Shape::Of(all(args)),
            Type::Option(t) => Shape::Of(vec![self.shape_of(t)]),
            Type::Tuple(ts) => Shape::Tuple(all(ts)),
            _ => Shape::Open,
        };

        if shape.has_length() {
            shape
        } else {
            Shape::Open
        }
    }

    fn function(&mut self, f: &'a Function) {
        let Signature { params, ret } = self.signature(f);
        self.locals.clear();
        self.changed.clear();
        find_changed(&f.body, &mut self.changed);

        for ((name, _), shape) in f.params.iter().zip(params) {
            // These come from the command line.
            if let Some((at, _)) = first_length(&shape).filter(|_| f.name == self.program.main) {
                self.unknown(&at, &shape);
            }

            self.locals.insert(name.clone(), shape);
        }

        self.ret = ret.clone();
        self.see(&f.body);

        // The method behind a `dyn` was looked at on its own, and C has lists of its own.
        if !matches!(f.body.kind, Kind::Dispatch(..) | Kind::C(_)) {
            self.given(&ret, &f.body, To::Value);
        }
    }

    fn signature(&self, f: &Function) -> Signature {
        let known = self.signatures.get(&f.span.start).cloned();
        known.unwrap_or(Signature { params: Vec::new(), ret: Shape::Open })
    }

    // ------------------------------------------------------------- what runs

    fn see(&mut self, e: &'a Expr) {
        match &e.kind {
            Kind::Block(stmts, last) => {
                stmts.iter().for_each(|s| self.stmt(s));
                last.iter().for_each(|e| self.see(e));
            }
            Kind::Match(x, arms) => {
                self.see(x);
                let shape = self.shape(x);

                for arm in arms {
                    self.bind(&arm.pat, &shape);

                    if let Some((pat, guard)) = &arm.guard {
                        self.bind(pat, &shape);
                        self.see(guard);
                    }

                    self.see(&arm.body);
                }
            }
            Kind::Return(x) => {
                self.see(x);
                self.given(&self.ret.clone(), x, To::Value);
            }
            // A `return` in these leaves only them.
            Kind::Closure { body, .. } | Kind::Inline(body) | Kind::Scope(_, body) => {
                let ret = std::mem::replace(&mut self.ret, Shape::Open);
                self.see(body);
                self.ret = ret;
            }
            _ => {
                e.parts_ref(&mut |x| self.see(x));
                self.parts_fit(e);
            }
        }
    }

    /// Does each value fit that a call, a struct or a variant gets here?
    fn parts_fit(&mut self, e: &'a Expr) {
        match &e.kind {
            Kind::Call(name, args) => {
                let f = self.program.fns.get(name);
                let mut wants = f.map(|f| self.signature(f).params).unwrap_or_default().into_iter();
                let written = f.and_then(|f| f.written.as_deref());
                let to = written.map_or_else(|| To::Library(method(name)), To::Function);

                for (i, x) in args.iter().enumerate() {
                    let want = wants.next().unwrap_or(Shape::Open);
                    self.given_at(&want, x, to, i == 0);
                }

                if let To::Library(name) = to {
                    self.adds_items(name, args);
                }
            }
            Kind::Std(name, args) => {
                args.iter().for_each(|x| self.given(&Shape::Open, x, To::Library(method(name))));
                self.adds_items(method(name), args);
            }
            Kind::CallValue(_, args) => args.iter().for_each(|x| self.given(&Shape::Open, x, To::Value)),
            Kind::Rust(f, args) => {
                for (x, t) in args.iter().zip(&f.params) {
                    if !matches!(t, RustTy::Ref(true, t) if matches!(**t, RustTy::Slice(_) | RustTy::Array(..))) {
                        self.given(&Shape::Open, x, To::Value);
                    }
                }
            }
            Kind::Struct(fields) | Kind::Update(_, fields) => {
                for (name, x) in fields {
                    self.given(&self.field(&e.ty, "", name), x, To::Value);
                }
            }
            Kind::Variant(name, xs) => {
                for (i, x) in xs.iter().enumerate() {
                    self.given(&self.payload(&e.ty, name, i), x, To::Value);
                }
            }
            _ => {}
        }
    }

    fn stmt(&mut self, s: &'a Stmt) {
        match s {
            Stmt::Let { pat, value, else_ } => {
                self.see(value);
                else_.iter().for_each(|e| self.see(e));
                match self.lets.get(&(value.span.start, value.span.end)).cloned() {
                    Some(want) => {
                        self.fits(&want, value);
                        self.changed.retain(|name| !binds(pat, name));
                        self.bind(pat, &want);
                    }
                    None => self.bind(pat, &self.shape(value)),
                }
            }
            Stmt::Assign(place, value) => {
                self.see(place);
                self.see(value);
                self.fits(&self.shape(place), value);
            }
            Stmt::Update(place, _, value, ..) => {
                self.see(place);
                self.see(value);

                // `xs ++= ys`
                let shape = self.shape(place);

                if matches!(shape, Shape::List(Some(_), _)) {
                    self.changes(&place.span, "this", &shape);
                } else {
                    self.fits(&shape, value);
                }
            }
            Stmt::For { pat, iter, body, .. } => {
                let shape = match iter {
                    Iter::Range(a, b, _) => {
                        self.see(a);
                        self.see(b);
                        Shape::Open
                    }
                    Iter::Items(x) => {
                        self.see(x);
                        self.shape(x).item()
                    }
                    Iter::User(x, _) | Iter::Rust(x, _) => {
                        self.see(x);
                        Shape::Open
                    }
                };

                self.bind(pat, &shape);
                self.see(body);
            }
            Stmt::While(cond, body) => {
                self.see(cond);
                self.see(body);
            }
            Stmt::Expr(e) => self.see(e),
        }
    }

    fn bind(&mut self, pat: &Pat, shape: &Shape) {
        match pat {
            Pat::Bind(name, ty, _) => {
                // What a variable starts with says nothing once something changes it.
                let is_known = matches!(ty, Ty::RefMut(_)) || !self.changed.contains(name);
                self.locals.insert(name.clone(), if is_known { shape.clone() } else { Shape::Open });
            }
            Pat::Tuple(_, ps) => ps.iter().enumerate().for_each(|(i, p)| self.bind(p, &shape.part(i))),
            Pat::Struct(ty, fields) => {
                for (field, p) in fields {
                    self.bind(p, &self.field(ty, "", &field.name));
                }
            }
            Pat::Variant(ty, v, ps) => {
                for (i, p) in ps.iter().enumerate() {
                    let of_type = self.payload(ty, &v.name, i);
                    let in_brackets = if v.name == "Err" { shape.part(1) } else { shape.part(0) };
                    let is_named = matches!(ty.strip(), Ty::Named(..));
                    self.bind(p, if is_named { &of_type } else { &in_brackets });
                }
            }
            Pat::Slice { before, rest, after, .. } => {
                let item = shape.item();
                before.iter().chain(after).for_each(|p| self.bind(p, &item));
                let rest_of = Shape::List(None, Box::new(item));
                rest.iter().for_each(|p| self.bind(p, &rest_of));
            }
            Pat::Deref(_, p) => self.bind(p, shape),
            Pat::Rust(t, p) => self.bind(p, &shape_in_rust(t)),
            Pat::As(a, b) => {
                self.bind(a, shape);
                self.bind(b, shape);
            }
            Pat::Or(ps) => ps.iter().for_each(|p| self.bind(p, shape)),
            Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => {}
        }
    }

    // ------------------------------------------------------------- what is known

    fn field(&self, of: &Ty, variant: &str, name: &str) -> Shape {
        let Ty::Named(of, _) = of.strip() else { return Shape::Open };
        let fields = self.fields.get(&(of.clone(), variant.to_string()));
        fields.and_then(|all| all.iter().find(|f| f.0 == name)).map_or(Shape::Open, |f| f.1.clone())
    }

    fn payload(&self, of: &Ty, variant: &str, i: usize) -> Shape {
        let Ty::Named(of, _) = of.strip() else { return Shape::Open };
        let fields = self.fields.get(&(of.clone(), variant.to_string()));
        fields.and_then(|all| all.get(i)).map_or(Shape::Open, |f| f.1.clone())
    }

    fn shape(&self, e: &Expr) -> Shape {
        match &e.kind {
            Kind::Local(name) => self.locals.get(name).cloned().unwrap_or(Shape::Open),
            Kind::Field(x, name) => match x.ty.strip() {
                Ty::Tuple(_) => name.parse().map_or(Shape::Open, |i| self.shape(x).part(i)),
                ty => self.field(ty, "", name),
            },
            Kind::Index(x, _) => self.shape(x).item(),
            Kind::Deref(x) | Kind::Copy(x) | Kind::Move(x) | Kind::Ref(x) | Kind::RefMut(x) | Kind::Await(x) => {
                self.shape(x)
            }
            Kind::Std("clone" | CONSTANT, xs) => xs.first().map_or(Shape::Open, |x| self.shape(x)),
            Kind::Call(name, _) => self.program.fns.get(name).map_or(Shape::Open, |f| self.signature(f).ret),
            Kind::Vector(xs) => Shape::List(Some((Count::Number(xs.len()), None)), Box::new(self.common(xs.iter()))),
            Kind::If(_, a, Some(b)) => self.common([&**a, b].into_iter()),
            Kind::Match(_, arms) => self.common(arms.iter().map(|arm| &arm.body)),
            Kind::Tuple(xs) => Shape::Tuple(xs.iter().map(|x| self.shape(x)).collect()),
            Kind::Variant(name, xs) if !matches!(e.ty, Ty::Named(..)) => {
                let parts = xs.iter().map(|x| self.shape(x));
                let before = (name == "Err").then_some(Shape::Open);
                Shape::Of(before.into_iter().chain(parts).collect())
            }
            Kind::Block(_, Some(x)) => self.shape(x),
            Kind::FromRust(t, _) => shape_in_rust(t),
            Kind::Rust(f, _) => shape_in_rust(&f.ret),
            _ => Shape::Open,
        }
    }

    /// What all of these are, if it is the same.
    fn common<'e>(&self, all: impl Iterator<Item = &'e Expr>) -> Shape {
        let leaves = |e: &Expr| matches!(e.kind, Kind::Block(_, None) | Kind::Return(_) | Kind::Break | Kind::Continue);
        let mut shapes = all.filter(|e| !leaves(e)).map(|e| self.shape(e));
        let Some(first) = shapes.next() else { return Shape::Open };
        let other = match shapes.find(|s| !s.agrees(&first)) {
            None => return first,
            Some(other) => other,
        };

        // One of several lengths, which fits no type.
        match (&first, &other) {
            (Shape::List(..), _) | (_, Shape::List(..)) if first.has_length() || other.has_length() => {
                Shape::List(Some((Count::Name(String::new()), None)), Box::new(Shape::Open))
            }
            _ => Shape::Open,
        }
    }

    // ------------------------------------------------------------- what has to fit

    /// A value that goes to a place of this type. With a `&mut`, a place whose type has no length
    /// could change one.
    fn given(&mut self, want: &Shape, x: &Expr, to: To) {
        self.given_at(want, x, to, true);
    }

    fn given_at(&mut self, want: &Shape, x: &Expr, to: To, is_first: bool) {
        if want.has_length() {
            return self.fits(want, x);
        }

        let shape = self.shape(x);

        if !matches!(x.ty, Ty::RefMut(_)) || !shape.has_length() {
            return;
        }

        let by = match to {
            // The list whose items it takes is gone after it.
            To::Library("extend") if !is_first => return,
            // `pair ()[0]` takes its item out of a list that nobody else has.
            To::Library(_) if is_lent_value(x) => return,
            To::Library(name) if KEEPS.contains(&name) => return,
            To::Library(name) if WITH_ITEMS.contains(&name) && shape.keeps_with_items(name) => return,
            // `ages["ann"].push x`
            To::Library("entry") | To::Value => "this",
            To::Library(name) | To::Function(name) => &format!("`{name}`"),
        };
        self.changes(&x.span, by, &shape);
    }

    /// `rows.push [1, 2]`, where `rows` is a `Vector<[u32; 3]>`.
    fn adds_items(&mut self, name: &str, args: &[Expr]) {
        let [of, .., new] = args else { return };
        let shape = self.shape(of);

        let item = match &shape {
            Shape::List(_, item) => (**item).clone(),
            Shape::Of(parts) => parts.last().cloned().unwrap_or(Shape::Open),
            _ => return,
        };

        match name {
            "push" | "insert" | "fill" => self.fits(&item, new),
            "extend" => self.fits(&Shape::List(None, Box::new(item)), new),
            _ => {}
        }
    }

    fn fits(&mut self, want: &Shape, e: &Expr) {
        if !want.has_length() {
            return;
        }

        match (want, &e.kind) {
            (_, Kind::Copy(x) | Kind::Move(x) | Kind::Ref(x) | Kind::RefMut(x) | Kind::Deref(x)) => self.fits(want, x),
            (_, Kind::Block(_, Some(x)) | Kind::Inline(x)) => self.fits(want, x),
            (_, Kind::Call(name, xs)) if xs.is_empty() && is_empty_list(want, name, self.program) => {}
            (_, Kind::Std(CONSTANT, xs)) => xs.iter().for_each(|x| self.fits(want, x)),
            (_, Kind::Block(_, None) | Kind::Return(_) | Kind::Break | Kind::Continue | Kind::Todo | Kind::Exit(_)) => {
            }
            (_, Kind::If(_, a, b)) => {
                self.fits(want, a);
                b.iter().for_each(|b| self.fits(want, b));
            }
            (_, Kind::Match(_, arms)) => arms.iter().for_each(|arm| self.fits(want, &arm.body)),
            (Shape::List(count, item), Kind::Vector(xs)) => {
                if let Some((Count::Number(n), at)) = count.as_ref().filter(|c| c.0 != Count::Number(xs.len())) {
                    self.wrong(&e.span, xs.len(), *n, at);
                } else if count.as_ref().is_some_and(|c| matches!(c.0, Count::Name(_))) {
                    self.unknown(&e.span, want);
                }

                xs.iter().for_each(|x| self.fits(item, x));
            }
            (Shape::Tuple(parts), Kind::Tuple(xs)) => parts.iter().zip(xs).for_each(|(s, x)| self.fits(s, x)),
            (Shape::Of(..), Kind::Variant(name, xs)) if !matches!(e.ty, Ty::Named(..)) => {
                let part = want.part(usize::from(name == "Err"));
                xs.iter().for_each(|x| self.fits(&part, x));
            }
            _ => self.same(want, &self.shape(e), &e.span),
        }
    }

    fn same(&mut self, want: &Shape, found: &Shape, at: &Span) {
        match (want, found) {
            _ if !want.has_length() => {}
            (Shape::List(Some((Count::Number(n), written)), _), Shape::List(Some((Count::Number(has), _)), _))
                if n != has =>
            {
                self.wrong(at, *has, *n, written);
            }
            (Shape::List(count, a), Shape::List(other, b)) => {
                let is_same = count.as_ref().is_none_or(|c| other.as_ref().is_some_and(|o| o.0 == c.0));

                if is_same {
                    self.same(a, b, at);
                } else {
                    self.unknown(at, want);
                }
            }
            (Shape::Tuple(a), Shape::Tuple(b)) | (Shape::Of(a), Shape::Of(b)) if a.len() == b.len() => {
                a.iter().zip(b).for_each(|(a, b)| self.same(a, b, at));
            }
            _ => self.unknown(at, want),
        }
    }

    // ------------------------------------------------------------- the errors

    fn wrong(&mut self, at: &Span, has: usize, says: usize, written: &Option<Written>) {
        let count = if has == 1 { "one value" } else { &format!("{has} values") };
        let help = format!("write {} for a list of any length", vector(written.as_ref()));
        self.error(at, format!("this list has {count}, and not {says}"), written.as_ref(), help);
    }

    fn unknown(&mut self, at: &Span, want: &Shape) {
        let written = first_length(want);
        let help = format!("write {}, or the length where the list comes from", vector(written.as_ref()));
        self.error(at, "nothing says how many values this list has".into(), written.as_ref(), help);
    }

    fn changes(&mut self, at: &Span, by: &str, shape: &Shape) {
        let written = first_length(shape);
        let help = format!("write {} for a list of any length", vector(written.as_ref()));
        self.error(at, format!("{by} can change how many values this list has"), written.as_ref(), help);
    }

    fn error(&mut self, at: &Span, message: String, written: Option<&Written>, help: String) {
        let mut e = CheckError::new("type-mismatch", at, message);
        e.notes.extend(written.map(|(at, _)| (at.clone(), "the length in its type".into())));
        e.help = Some(help);
        self.errors.push(e);
    }
}

/// The type of such a list with any length.
fn vector(written: Option<&Written>) -> String {
    format!("`Vector<{}>`", written.map_or("…", |(_, item)| item))
}

/// `sort` for `vector.sort`, `vector_sort` and `sort_12` of the library.
fn method(core: &str) -> &str {
    let name = core.rsplit('.').next().unwrap_or(core);
    let name = crate::lower::source_name(name).unwrap_or(name);
    let name = name.strip_prefix("vector_").unwrap_or(name);
    // `sort_numbers` and its like are other ways to do a `sort`.
    name.strip_suffix("_numbers").or(name.strip_suffix("_lent")).unwrap_or(name)
}

/// A `&mut` of a value that has no name.
fn is_lent_value(e: &Expr) -> bool {
    let Kind::RefMut(x) = &e.kind else { return false };
    let mut place = &**x;

    while let Kind::Field(x, _) | Kind::Index(x, _) = &place.kind {
        place = x;
    }

    !matches!(place.kind, Kind::Local(_) | Kind::Deref(_))
}

/// `Map.new` of the library has nothing in it with a wrong length.
fn is_empty_list(want: &Shape, core: &str, program: &Program) -> bool {
    let is_library = program.fns.get(core).is_some_and(|f| f.written.is_none());
    is_library && matches!(method(core), "new" | "default") && !matches!(want, Shape::List(Some(_), _))
}

/// The variables that it gives a new value, or lends with a `&mut`, in whole or in part.
fn find_changed<'a>(e: &'a Expr, found: &mut HashSet<String>) {
    let mut note = |mut place: &'a Expr| loop {
        match &place.kind {
            Kind::Field(x, _) | Kind::Index(x, _) | Kind::Deref(x) => place = x,
            Kind::Local(name) => {
                found.insert(name.clone());
                break;
            }
            _ => break,
        }
    };

    match &e.kind {
        Kind::RefMut(x) => note(x),
        Kind::Block(stmts, _) => {
            for s in stmts {
                if let Stmt::Assign(place, _) | Stmt::Update(place, ..) = s {
                    note(place);
                }
            }
        }
        _ => {}
    }

    e.parts_ref(&mut |x| find_changed(x, found));
}

fn binds(pat: &Pat, of: &str) -> bool {
    match pat {
        Pat::Bind(name, ..) => name == of,
        Pat::Tuple(_, ps) | Pat::Variant(_, _, ps) | Pat::Or(ps) => ps.iter().any(|p| binds(p, of)),
        Pat::Struct(_, fields) => fields.iter().any(|(_, p)| binds(p, of)),
        Pat::Slice { before, rest, after, .. } => {
            before.iter().chain(rest.as_deref()).chain(after).any(|p| binds(p, of))
        }
        Pat::Deref(_, p) | Pat::Rust(_, p) => binds(p, of),
        Pat::As(a, b) => binds(a, of) || binds(b, of),
        Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Range(..) | Pat::Str(_) => false,
    }
}

fn first_length(shape: &Shape) -> Option<Written> {
    match shape {
        Shape::Open => None,
        Shape::List(Some((_, at)), _) => at.clone(),
        Shape::List(None, item) => first_length(item),
        Shape::Tuple(parts) | Shape::Of(parts) => parts.iter().find_map(first_length),
    }
}

fn shape_in_rust(t: &RustTy) -> Shape {
    match t {
        RustTy::Array(t, n) => {
            let count = n.parse().map_or_else(|_| Count::Name(n.clone()), Count::Number);
            Shape::List(Some((count, None)), Box::new(shape_in_rust(t)))
        }
        RustTy::Vec(t) | RustTy::Slice(t) => Shape::List(None, Box::new(shape_in_rust(t))),
        RustTy::Ref(_, t) | RustTy::Box(t) => shape_in_rust(t),
        RustTy::Option(t) => Shape::Of(vec![shape_in_rust(t)]),
        RustTy::Result(t, e) => Shape::Of(vec![shape_in_rust(t), shape_in_rust(e)]),
        RustTy::Tuple(ts) => Shape::Tuple(ts.iter().map(shape_in_rust).collect()),
        _ => Shape::Open,
    }
}
