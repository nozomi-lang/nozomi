//! Run-time values of the interpreter.
//!
//! Aggregates live behind `Rc<RefCell<…>>`, so a borrow or a move shares
//! them instead of copying. That is safe because the borrow checker
//! rejects every program where the sharing could be seen, and the
//! interpreter trusts it. `Copy` structs are copied at
//! every binding site (`Value::copied`), so they behave as values.

use crate::ast::{Arm, Expr, FnDef, Pat, Span};
use crate::Whole;
use nozomi_syntax::table::HashMap;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

pub type Env<'a> = Rc<Scope<'a>>;

pub struct Scope<'a> {
    pub vars: RefCell<Vec<(String, Slot<'a>)>>,
    /// The last place of each name in `vars`, for the names of the whole program: a big one
    /// has thousands.
    places: Option<RefCell<HashMap<String, usize>>>,
    pub parent: Option<Env<'a>>,
    /// How many of the parent's variables this scope sees: those that were
    /// there when it was made. So a later `let` doesn't reach a closure.
    seen: usize,
}

impl<'a> Scope<'a> {
    pub fn new(parent: Option<Env<'a>>) -> Env<'a> {
        let seen = parent.as_ref().map_or(0, |p| p.vars.borrow().len());
        let places = parent.is_none().then(RefCell::default);
        Rc::new(Scope { vars: RefCell::default(), places, parent, seen })
    }

    /// An empty scope that sees the first `seen` variables of `parent`, also
    /// those that are still to come.
    pub fn seeing(parent: Env<'a>, seen: usize) -> Env<'a> {
        Rc::new(Scope { vars: RefCell::default(), places: None, parent: Some(parent), seen })
    }

    pub fn define(&self, name: &str, slot: Slot<'a>) {
        let mut vars = self.vars.borrow_mut();

        if let Some(places) = &self.places {
            places.borrow_mut().insert(name.to_string(), vars.len());
        }

        vars.push((name.to_string(), slot));
    }

    pub fn lookup(&self, name: &str) -> Option<Slot<'a>> {
        self.find(name, usize::MAX)
    }

    fn find(&self, name: &str, seen: usize) -> Option<Slot<'a>> {
        let vars = self.vars.borrow();

        if let Some(places) = &self.places {
            match places.borrow().get(name) {
                None => return None,
                Some(&at) if at < seen => return Some(vars[at].1.clone()),
                // A later one hides the one that is seen.
                Some(_) => {}
            }
        }

        // Latest first: a `let` shadows an earlier one.
        if let Some((_, slot)) = vars[..seen.min(vars.len())].iter().rev().find(|(n, _)| n == name) {
            return Some(slot.clone());
        }

        self.parent.as_ref().and_then(|p| p.find(name, self.seen))
    }
}

/// Where a name's value lives: its own cell, or a place inside an
/// aggregate (`for mut x in xs`, `match &mut s with | .Failed n -> …`,
/// such a name stands for the place itself).
#[derive(Clone)]
pub enum Slot<'a> {
    Own(Rc<RefCell<Value<'a>>>),
    /// A `&mut` parameter: a new value goes into the one that was lent.
    Lent(Rc<RefCell<Value<'a>>>),
    Place(Container<'a>, usize),
    /// A `const` or a part of one. Reading it shares the value, and whoever may
    /// keep or change that takes a copy.
    Const(Rc<Value<'a>>),
    /// A `const` with an Atomic in it, which even a reader can change. So each
    /// use gets a new one.
    New(Rc<Value<'a>>),
    /// `xs[2..5]`, for a method that changes it.
    Part(Rc<Part<'a>>),
}

/// The method gets these items of `whole` as a Vector, and they go back after it.
pub struct Part<'a> {
    whole: Rc<RefCell<Vec<Value<'a>>>>,
    places: Range<usize>,
    pub items: Rc<RefCell<Vec<Value<'a>>>>,
}

impl<'a> Part<'a> {
    pub fn new(whole: Rc<RefCell<Vec<Value<'a>>>>, places: Range<usize>) -> Self {
        let items = Rc::new(RefCell::new(whole.borrow()[places.clone()].to_vec()));
        Part { whole, places, items }
    }

    /// `places` of this part.
    pub fn part(&self, places: Range<usize>) -> Self {
        let start = self.places.start;
        let places = start + places.start..start + places.end;
        Part::new(self.whole.clone(), places)
    }

    pub fn write(&self) {
        self.whole.borrow_mut()[self.places.clone()].clone_from_slice(&self.items.borrow());
    }
}

#[derive(Clone)]
pub enum Container<'a> {
    List(Rc<RefCell<Vec<Value<'a>>>>),
    Struct(Rc<Obj<'a>>),
    Variant(Rc<VariantVal<'a>>),
    Tuple(Rc<RefCell<Vec<Value<'a>>>>),
    /// The values of a map, in its order.
    Map(Rc<RefCell<MapData<'a>>>),
    /// What a raw pointer points at.
    Ptr(Slots<'a>),
}

impl<'a> Value<'a> {
    /// Does everyone who holds this value see a change to it? A number is
    /// copied instead, and so are a function and a pointer.
    pub fn is_shared(&self) -> bool {
        match self {
            Value::List(_) | Value::Map(_) | Value::Str(_) | Value::Atomic(_) | Value::Lent(_) => true,
            Value::Struct(o) => !o.ty.copy,
            _ => false,
        }
    }
    /// Put `new` where everyone who shares this value sees it. False for a
    /// value that isn't shared, such as a number.
    pub fn replace(&self, new: &Value<'a>) -> bool {
        match (self, new.deep_clone()) {
            (Value::List(a), Value::List(b)) => *a.borrow_mut() = b.take(),
            (Value::Map(a), Value::Map(b)) => *a.borrow_mut() = b.take(),
            (Value::Str(a), Value::Str(b)) => *a.borrow_mut() = std::mem::take(&mut *b.borrow_mut()),
            (Value::Struct(a), Value::Struct(b)) => *a.fields.borrow_mut() = b.fields.take(),
            (Value::Atomic(a), Value::Atomic(b)) => *a.borrow_mut() = contents(b),
            _ => return false,
        }

        true
    }
    /// Puts what is in `new` where everyone who shares this value sees it, and
    /// gives what was there. A value that isn't shared, such as a number, gives
    /// `new` back as an error.
    pub fn swap(&self, new: Value<'a>) -> Result<Value<'a>, Value<'a>> {
        Ok(match (self, new) {
            (Value::List(a), Value::List(b)) => Value::list(a.replace(contents(b))),
            (Value::Map(a), Value::Map(b)) => Value::Map(Rc::new(RefCell::new(a.replace(contents(b))))),
            (Value::Atomic(a), Value::Atomic(b)) => Value::Atomic(Rc::new(RefCell::new(a.replace(contents(b))))),
            (Value::Str(a), Value::Str(b)) => {
                let new = b.borrow().to_string();
                Value::str(std::mem::replace(&mut *a.borrow_mut(), new))
            }
            (Value::Struct(a), Value::Struct(b)) if !a.ty.copy => {
                let new = b.fields.borrow().clone();
                Value::Struct(Rc::new(Obj { ty: a.ty.clone(), fields: RefCell::new(a.fields.replace(new)) }))
            }
            (_, new) => return Err(new),
        })
    }
}

/// What is in a cell, without a copy if nobody else has it.
fn contents<T: Clone>(cell: Rc<RefCell<T>>) -> T {
    Rc::try_unwrap(cell).map_or_else(|cell| cell.borrow().clone(), RefCell::into_inner)
}

impl<'a> Slot<'a> {
    pub fn lent(self) -> Self {
        match self {
            Slot::Own(c) => Slot::Lent(c),
            other => other,
        }
    }
    pub fn own(v: Value<'a>) -> Self {
        Slot::Own(Rc::new(RefCell::new(v)))
    }
    pub fn constant(v: Value<'a>) -> Self {
        if v.has_atomic() {
            Slot::New(Rc::new(v))
        } else {
            Slot::Const(Rc::new(v))
        }
    }
    pub fn get(&self) -> Value<'a> {
        match self {
            Slot::Own(c) | Slot::Lent(c) => c.borrow().clone(),
            Slot::Place(c, i) => c.get(*i),
            Slot::Const(v) => (**v).clone(),
            Slot::New(v) => v.deep_clone(),
            Slot::Part(part) => Value::List(part.items.clone()),
        }
    }
    pub fn set(&self, v: Value<'a>) {
        match self {
            Slot::Own(c) => *c.borrow_mut() = v,
            Slot::Lent(c) => {
                if !c.borrow().replace(&v) {
                    *c.borrow_mut() = v;
                }
            }
            Slot::Place(c, i) => c.set(*i, v),
            // The one that changed was a copy.
            Slot::Const(_) | Slot::New(_) => {}
            // The items were changed where they are.
            Slot::Part(_) => {}
        }
    }
}

impl<'a> Container<'a> {
    pub fn get(&self, i: usize) -> Value<'a> {
        match self {
            Container::List(l) | Container::Tuple(l) => l.borrow()[i].clone(),
            Container::Struct(o) => o.fields.borrow()[i].clone(),
            Container::Variant(v) => v.fields.borrow()[i].clone(),
            Container::Map(m) => m.borrow().entries[i].1.clone(),
            Container::Ptr(s) => s.borrow()[i].clone().expect("it was read"),
        }
    }
    pub fn set(&self, i: usize, value: Value<'a>) {
        match self {
            Container::List(l) | Container::Tuple(l) => l.borrow_mut()[i] = value,
            Container::Struct(o) => o.fields.borrow_mut()[i] = value,
            Container::Variant(v) => v.fields.borrow_mut()[i] = value,
            Container::Map(m) => m.borrow_mut().entries[i].1 = value,
            Container::Ptr(s) => s.borrow_mut()[i] = Some(value),
        }
    }
}

pub enum TypeKind<'a> {
    Struct {
        fields: Vec<String>,
    },
    Enum {
        variants: Vec<VariantInfo>,
    },
    /// A built-in namespace: `Vector`, `String`, `u32`, `Fs`, …
    Builtin,
    #[allow(dead_code)]
    Phantom(&'a ()),
}

pub struct VariantInfo {
    pub name: String,
    pub arity: usize,
    pub record: Option<Vec<String>>,
}

pub struct TypeInfo<'a> {
    pub name: String,
    pub kind: TypeKind<'a>,
    pub copy: bool,
    pub deriving: Vec<String>,
    pub collection: Option<crate::link::Collection>,
    pub methods: RefCell<HashMap<String, &'a FnDef>>,
    pub by_hand: Cell<ByHand>,
    /// The program gives it an `impl Drop`.
    pub has_destructor: Cell<bool>,
}

/// What a type has an `impl` for, instead of a `deriving`.
#[derive(Clone, Copy, Default)]
pub struct ByHand {
    /// The method that says if two are equal: `eq`, or `cmp` if there is only an order.
    pub eq: Option<&'static str>,
    pub ord: bool,
    pub clone: bool,
}

pub struct Obj<'a> {
    pub ty: Rc<TypeInfo<'a>>,
    pub fields: RefCell<Vec<Value<'a>>>,
}

pub struct VariantVal<'a> {
    /// The enum, when known; `Some`, `None`, `Ok` and `Err` have none.
    pub ty: Option<Rc<TypeInfo<'a>>>,
    pub name: String,
    pub fields: RefCell<Vec<Value<'a>>>,
    pub field_names: Option<Vec<String>>,
}

pub struct LanesVal<'a> {
    /// `f32x8`
    pub ty: String,
    pub items: Vec<Value<'a>>,
}

pub enum Func<'a> {
    User {
        def: &'a FnDef,
        env: Env<'a>,
        fallible: bool,
        self_ty: Option<Rc<TypeInfo<'a>>>,
    },
    Closure {
        params: &'a [Pat],
        unit: bool,
        /// Its value is dropped: the body ends in an `ignorable val`.
        drop: bool,
        body: &'a Expr,
        env: Env<'a>,
    },
    Function {
        arms: &'a [Arm],
        env: Env<'a>,
    },
    /// A method with its receiver: `carrier.label_for` before its argument.
    Bound {
        recv: Value<'a>,
        method: Rc<Func<'a>>,
    },
    Builtin {
        name: String,
        recv: Option<Value<'a>>,
    },
    VariantCtor {
        ty: Option<Rc<TypeInfo<'a>>>,
        name: String,
        arity: usize,
    },
    /// `String.trim`: a method whose first argument is its receiver. The span
    /// is where it is named.
    Method {
        name: String,
        span: Span,
    },
    Compose(Value<'a>, Value<'a>),
}

pub enum Text<'a> {
    /// The second one is its `.bytes` as a list, once the program asked for them.
    Whole(RefCell<String>, RefCell<Option<Value<'a>>>),
    Part(Rc<Text<'a>>, Span),
}

impl<'a> Text<'a> {
    pub fn borrow(&self) -> std::cell::Ref<'_, str> {
        use std::cell::Ref;

        match self {
            Self::Whole(s, _) => Ref::map(s.borrow(), String::as_str),
            Self::Part(text, range) => Ref::map(text.borrow(), |s| &s[range.clone()]),
        }
    }

    pub fn borrow_mut(&self) -> std::cell::RefMut<'_, String> {
        let Self::Whole(s, bytes) = self else { unreachable!("a borrowed text is read only") };
        bytes.take();
        s.borrow_mut()
    }

    /// The program only borrows them, so all can share one list until the text changes.
    pub fn bytes(&self) -> Value<'a> {
        let list = || Value::list(self.borrow().bytes().map(|b| Value::Int(b.into())).collect());

        match self {
            Self::Whole(_, bytes) => bytes.borrow_mut().get_or_insert_with(list).clone(),
            Self::Part(..) => list(),
        }
    }
}

#[derive(Clone)]
pub enum Value<'a> {
    Unit,
    Bool(bool),
    Int(i64),
    /// One that doesn't fit an `i64`.
    Large(Rc<Whole>),
    /// An `f64`.
    Float(f64),
    /// An `f32`.
    Single(f32),
    Char(char),
    Str(Rc<Text<'a>>),
    Tuple(Rc<RefCell<Vec<Value<'a>>>>),
    /// `Vector`, arrays and slices.
    List(Rc<RefCell<Vec<Value<'a>>>>),
    Map(Rc<RefCell<MapData<'a>>>),
    /// `start..end`, with the end left out.
    Range(Rc<(i128, i128)>),
    /// A Vector whose items are still to be made. Only the next step of a chain
    /// gets to see it.
    Steps(Rc<crate::builtins::steps::Steps<'a>>),
    /// `Atomic<T>`. The interpreter has one thread.
    Atomic(Rc<RefCell<Value<'a>>>),
    /// A raw pointer: some allocated slots, and which one. No slots is null.
    Ptr(Option<Slots<'a>>, usize),
    /// An open file. It closes when no value has it any more.
    Opened(Rc<RefCell<dyn std::any::Any>>),
    /// A SIMD type.
    Lanes(Rc<LanesVal<'a>>),
    Struct(Rc<Obj<'a>>),
    Variant(Rc<VariantVal<'a>>),
    Func(Rc<Func<'a>>),
    Type(Rc<TypeInfo<'a>>),
    /// The `&mut` in `Some &mut x`: a name that a pattern gives it stands for
    /// that place.
    Lent(Rc<Slot<'a>>),
}

/// Allocated memory. A slot nobody wrote to is empty.
pub type Slots<'a> = Rc<RefCell<Vec<Option<Value<'a>>>>>;

/// The type of an operation on whole numbers.
#[derive(Clone, Copy)]
pub struct IntType {
    pub name: &'static str,
    /// Its range, as far as an `i64` goes.
    pub small: (i64, i64),
}
impl IntType {
    pub fn new(name: &'static str) -> IntType {
        let (lo, hi) = crate::check::int_range(name);
        IntType { name, small: (lo.try_into().unwrap_or(i64::MIN), hi.try_into().unwrap_or(i64::MAX)) }
    }
}

/// An insertion-ordered map.
#[derive(Clone, Default)]
pub struct MapData<'a> {
    pub entries: Vec<(Value<'a>, Value<'a>)>,
    /// Anyone may choose the keys, so it has the hash of Rust.
    pub index: std::collections::HashMap<Key, usize>,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    Unit,
    Bool(bool),
    Int(i64),
    Large(Whole),
    Char(char),
    Str(String),
    Tuple(Vec<Key>),
    List(Vec<Key>),
    Variant(String, Vec<Key>),
}

impl<'a> MapData<'a> {
    pub fn get(&self, k: &Key) -> Option<&Value<'a>> {
        self.index.get(k).map(|&i| &self.entries[i].1)
    }
    pub fn insert(&mut self, key: Key, kv: Value<'a>, v: Value<'a>) -> Option<Value<'a>> {
        if let Some(&i) = self.index.get(&key) {
            Some(std::mem::replace(&mut self.entries[i].1, v))
        } else {
            self.index.insert(key, self.entries.len());
            self.entries.push((kv, v));
            None
        }
    }
    pub fn remove(&mut self, key: &Key) -> Option<Value<'a>> {
        let i = self.index.remove(key)?;
        let (_, v) = self.entries.remove(i);

        for idx in self.index.values_mut() {
            if *idx > i {
                *idx -= 1;
            }
        }

        Some(v)
    }
}

impl<'a> Value<'a> {
    pub fn str(s: impl Into<String>) -> Self {
        Value::Str(Rc::new(Text::Whole(RefCell::new(s.into()), RefCell::default())))
    }
    pub fn list(items: Vec<Value<'a>>) -> Self {
        Value::List(Rc::new(RefCell::new(items)))
    }
    pub fn whole(n: impl Into<Whole>) -> Self {
        let n = n.into();
        i64::try_from(n).map_or_else(|_| Value::Large(Rc::new(n)), Value::Int)
    }
    /// `whole`, for a loop's counter.
    pub fn number(n: i128) -> Self {
        i64::try_from(n).map_or_else(|_| Value::whole(n), Value::Int)
    }
    pub fn range(start: i128, end: i128) -> Self {
        Value::Range(Rc::new((start, end)))
    }
    pub fn as_whole(&self) -> Option<Whole> {
        match self {
            Value::Int(n) => Some((*n).into()),
            Value::Large(n) => Some(**n),
            _ => None,
        }
    }
    pub fn tuple(items: Vec<Value<'a>>) -> Self {
        Value::Tuple(Rc::new(RefCell::new(items)))
    }
    /// The parts of a pair.
    pub fn pair(&self) -> Option<(Value<'a>, Value<'a>)> {
        match self {
            Value::Tuple(t) => match &t.borrow()[..] {
                [a, b] => Some((a.clone(), b.clone())),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn variant(name: &str, fields: Vec<Value<'a>>) -> Self {
        Value::Variant(Rc::new(VariantVal {
            ty: None,
            name: name.to_string(),
            fields: RefCell::new(fields),
            field_names: None,
        }))
    }
    /// The value itself, also when it is in a place that was lent.
    pub fn read(&self) -> Value<'a> {
        match self {
            Value::Lent(at) => at.get().read(),
            v => v.clone(),
        }
    }
    pub fn some(v: Value<'a>) -> Self {
        Self::variant("Some", vec![v])
    }
    pub fn none() -> Self {
        Self::variant("None", vec![])
    }
    pub fn ok(v: Value<'a>) -> Self {
        Self::variant("Ok", vec![v])
    }
    pub fn err(v: Value<'a>) -> Self {
        Self::variant("Err", vec![v])
    }
    pub fn option(v: Option<Value<'a>>) -> Self {
        match v {
            Some(v) => Self::some(v),
            None => Self::none(),
        }
    }

    /// The value as stored at a new binding: what is `Copy` is copied. What
    /// isn't `Copy` is moved, so nobody can see that it is shared.
    pub fn copied(&self) -> Value<'a> {
        match self {
            Value::Struct(o) if o.ty.copy => Value::Struct(Rc::new(Obj {
                ty: o.ty.clone(),
                fields: RefCell::new(o.fields.borrow().iter().map(|f| f.copied()).collect()),
            })),
            Value::Tuple(t) => Value::tuple(t.borrow().iter().map(|x| x.copied()).collect()),
            // An Option and a Result are `Copy` when their values are.
            Value::Variant(v) if v.ty.as_ref().is_none_or(|t| t.copy) && !v.fields.borrow().is_empty() => {
                Value::Variant(Rc::new(VariantVal {
                    ty: v.ty.clone(),
                    name: v.name.clone(),
                    fields: RefCell::new(v.fields.borrow().iter().map(|f| f.copied()).collect()),
                    field_names: v.field_names.clone(),
                }))
            }
            other => other.clone(),
        }
    }

    /// What a `move fun` takes along. It can take one field and leave the others, so each
    /// field is copied or moved on its own.
    pub fn with_own_fields(&self) -> Value<'a> {
        match self {
            Value::Struct(o) => Value::Struct(Rc::new(Obj {
                ty: o.ty.clone(),
                fields: RefCell::new(o.fields.borrow().iter().map(|f| f.with_own_fields()).collect()),
            })),
            Value::Tuple(t) => Value::tuple(t.borrow().iter().map(|x| x.with_own_fields()).collect()),
            other => other.copied(),
        }
    }

    fn has_atomic(&self) -> bool {
        let any = |items: &RefCell<Vec<Value<'a>>>| items.borrow().iter().any(Value::has_atomic);

        match self {
            Value::Atomic(_) => true,
            Value::Tuple(items) | Value::List(items) => any(items),
            Value::Struct(o) => any(&o.fields),
            Value::Variant(v) => any(&v.fields),
            Value::Map(m) => m.borrow().entries.iter().any(|e| e.1.has_atomic()),
            _ => false,
        }
    }

    /// The struct or enum it is a value of.
    pub fn ty(&self) -> Option<&Rc<TypeInfo<'a>>> {
        match self {
            Value::Struct(o) => Some(&o.ty),
            Value::Variant(v) => v.ty.as_ref(),
            _ => None,
        }
    }

    /// A deep copy.
    pub fn deep_clone(&self) -> Value<'a> {
        match self {
            Value::Str(s) => Value::str(s.borrow().to_string()),
            Value::Tuple(t) => Value::tuple(t.borrow().iter().map(|v| v.deep_clone()).collect()),
            Value::List(l) => Value::list(l.borrow().iter().map(|v| v.deep_clone()).collect()),
            Value::Map(m) => {
                let m = m.borrow();
                Value::Map(Rc::new(RefCell::new(MapData {
                    entries: m.entries.iter().map(|(k, v)| (k.deep_clone(), v.deep_clone())).collect(),
                    index: m.index.clone(),
                })))
            }
            Value::Struct(o) => Value::Struct(Rc::new(Obj {
                ty: o.ty.clone(),
                fields: RefCell::new(o.fields.borrow().iter().map(|f| f.deep_clone()).collect()),
            })),
            Value::Variant(v) => Value::Variant(Rc::new(VariantVal {
                ty: v.ty.clone(),
                name: v.name.clone(),
                fields: RefCell::new(v.fields.borrow().iter().map(|f| f.deep_clone()).collect()),
                field_names: v.field_names.clone(),
            })),
            Value::Atomic(a) => Value::Atomic(Rc::new(RefCell::new(a.borrow().clone()))),
            other => other.clone(),
        }
    }

    pub fn as_float(&self) -> Option<f64> {
        match self {
            Value::Float(x) => Some(*x),
            Value::Single(x) => Some(*x as f64),
            _ => None,
        }
    }
    pub fn float(x: f64, is_single: bool) -> Value<'a> {
        if is_single {
            Value::Single(x as f32)
        } else {
            Value::Float(x)
        }
    }

    pub fn type_name(&self) -> String {
        match self {
            Value::Unit => "()".into(),
            Value::Bool(_) => "bool".into(),
            Value::Int(_) | Value::Large(_) => "integer".into(),
            Value::Float(_) | Value::Single(_) => "float".into(),
            Value::Char(_) => "char".into(),
            Value::Str(_) => "String".into(),
            Value::Tuple(_) => "tuple".into(),
            Value::List(_) => "Vector".into(),
            Value::Map(_) => "Map".into(),
            Value::Range(_) => "Range".into(),
            Value::Steps(_) => "Vector".into(),
            Value::Atomic(_) => "Atomic".into(),
            Value::Ptr(..) | Value::Opened(_) => "raw pointer".into(),
            Value::Lanes(l) => l.ty.clone(),
            Value::Struct(o) => o.ty.name.clone(),
            Value::Variant(v) => match &v.ty {
                Some(t) => t.name.clone(),
                None => match v.name.as_str() {
                    "Some" | "None" => "Option".into(),
                    _ => "Result".into(),
                },
            },
            Value::Func(_) => "function".into(),
            Value::Type(t) => format!("type {}", t.name),
            Value::Lent(at) => at.get().type_name(),
        }
    }

    /// A map key, for values that can be one.
    pub fn key(&self) -> Option<Key> {
        Some(match self {
            Value::Unit => Key::Unit,
            Value::Bool(b) => Key::Bool(*b),
            Value::Int(n) => Key::Int(*n),
            Value::Large(n) => Key::Large(**n),
            Value::Char(c) => Key::Char(*c),
            Value::Str(s) => Key::Str(s.borrow().to_string()),
            Value::Range(ends) => Key::Tuple(vec![Value::number(ends.0).key()?, Value::number(ends.1).key()?]),
            Value::List(l) => Key::List(l.borrow().iter().map(Value::key).collect::<Option<_>>()?),
            Value::Tuple(t) => Key::Tuple(t.borrow().iter().map(|v| v.key()).collect::<Option<_>>()?),
            Value::Variant(v) => {
                Key::Variant(v.name.clone(), v.fields.borrow().iter().map(|v| v.key()).collect::<Option<_>>()?)
            }
            Value::Struct(o) => {
                Key::Variant(o.ty.name.clone(), o.fields.borrow().iter().map(|v| v.key()).collect::<Option<_>>()?)
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_the_whole_program_is_the_last_one_that_was_there() {
        let define = |scope: &Env, name: &str, is_first: bool| {
            scope.define(name, Slot::Const(Rc::new(Value::Bool(is_first))));
        };
        let is_first = |scope: &Env, name: &str| match scope.lookup(name) {
            Some(Slot::Const(value)) => Some(matches!(*value, Value::Bool(true))),
            _ => None,
        };
        let program = Scope::new(None);
        define(&program, "a", true);
        let before = Scope::new(Some(program.clone()));
        define(&program, "a", false);
        define(&program, "b", true);
        let after = Scope::new(Some(program.clone()));

        assert_eq!((is_first(&before, "a"), is_first(&before, "b")), (Some(true), None));
        assert_eq!((is_first(&after, "a"), is_first(&after, "b")), (Some(false), Some(true)));
        assert_eq!((is_first(&program, "a"), is_first(&program, "c")), (Some(false), None));
    }
}
