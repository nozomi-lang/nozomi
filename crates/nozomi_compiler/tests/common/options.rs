//! Random functions with Options and Results inside one another, in lists and in Maps, and with
//! every method that they have. They use the types of `own.rs`.

use super::Rng;
use std::fmt::Write as _;

#[derive(Clone, PartialEq)]
enum Type {
    One(&'static str),
    Maybe(Box<Type>),
    Tried(Box<Type>, &'static str),
    List(Box<Type>),
    Pair(Box<Type>, &'static str),
}

use Type::*;

/// All of them have `==`, an order and a clone.
const SIMPLE: [&str; 12] =
    ["u8", "Duration", "i64", "i128", "u128", "bool", "()", "char", "String", "Tag", "Card", "Level"];
const ERRORS: [&str; 4] = ["String", "i64", "Tag", "u128"];

impl Type {
    fn name(&self) -> String {
        match self {
            One(name) => name.to_string(),
            Maybe(of) => format!("Option<{}>", of.name()),
            Tried(of, error) => format!("Result<{}, {error}>", of.name()),
            List(of) => format!("Vector<{}>", of.name()),
            Pair(of, other) => format!("({}, {other})", of.name()),
        }
    }
}

struct Function<'r> {
    rng: &'r mut Rng,
    out: String,
    names: Vec<(String, Type)>,
    count: usize,
}

pub fn function(rng: &mut Rng, name: &str) -> String {
    let mut f = Function { rng, out: format!("let {name} (n: i64) =\n"), names: vec![], count: 0 };

    for _ in 0..4 {
        f.new_name();
    }

    for _ in 0..12 + f.rng.below(8) {
        let (name, ty) = f.rng.pick(&f.names).clone();
        f.use_one(&name, &ty);
    }

    // Some functions end early, at an `unwrap` of nothing.
    for (name, ty) in f.names.clone() {
        f.show(&name);

        match &ty {
            Maybe(_) | Tried(..) if f.rng.chance(1, 2) => f.show(&format!("{name}.unwrap")),
            Maybe(_) | Tried(..) => f.show(&format!("{name}.expect \"no {name}\"")),
            _ => {}
        }
    }

    f.out.push('\n');
    f.out
}

impl Function<'_> {
    fn line(&mut self, text: &str) {
        for line in text.lines() {
            writeln!(self.out, "  {line}").unwrap();
        }
    }
    fn show(&mut self, value: &str) {
        self.line(&format!("print \"#{{{value}:?}}\""));
    }

    fn a_type(&mut self, depth: usize) -> Type {
        let of = |f: &mut Self| Box::new(f.a_type(depth - 1));

        match self.rng.below(if depth == 0 { 1 } else { 9 }) {
            0 => One(self.rng.pick(&SIMPLE)),
            1..=4 => Maybe(of(self)),
            5 | 6 => Tried(of(self), self.rng.pick(&ERRORS)),
            7 => List(of(self)),
            _ => Pair(of(self), self.rng.pick(&SIMPLE)),
        }
    }

    fn new_name(&mut self) -> String {
        let of = Box::new(self.a_type(2));
        let ty = if self.rng.chance(2, 3) { Maybe(of) } else { Tried(of, self.rng.pick(&ERRORS)) };
        let value = self.value(&ty);
        self.new_name_of(ty, &value)
    }
    fn new_name_of(&mut self, ty: Type, value: &str) -> String {
        self.count += 1;
        let name = format!("v{}", self.count);
        self.line(&format!("let mut {name}: {} = {value}", ty.name()));
        self.names.push((name.clone(), ty));
        name
    }

    fn value(&mut self, ty: &Type) -> String {
        let all: Vec<String> = self.names.iter().filter(|n| n.1 == *ty).map(|n| n.0.clone()).collect();

        if !all.is_empty() && self.rng.chance(1, 4) {
            return format!("{}.clone", self.rng.pick(&all));
        }

        match ty {
            One(name) => self.simple(name),
            Maybe(_) if self.rng.chance(1, 4) => "None".into(),
            Maybe(of) => format!("(Some {})", self.value(of)),
            Tried(_, error) if self.rng.chance(1, 4) => format!("(Err {})", self.simple(error)),
            Tried(of, _) => format!("(Ok {})", self.value(of)),
            List(of) => {
                let items: Vec<String> = (0..self.rng.below(4)).map(|_| self.value(of)).collect();
                format!("[{}]", items.join(", "))
            }
            Pair(of, other) => format!("({}, {})", self.value(of), self.simple(other)),
        }
    }
    fn simple(&mut self, name: &str) -> String {
        let n = self.rng.below(4);

        match name {
            "bool" => self.rng.pick(&["true", "false"]).to_string(),
            "()" => "()".into(),
            "char" => self.rng.pick(&["'a'", "'ž'"]).to_string(),
            "String" => self.rng.pick(&["\"\"", "\"a\"", "\"b\""]).to_string(),
            "Tag" => format!("(Tag {{ text: \"t\", copies: {n} }})"),
            "Card" => format!("(Card {{ suit: {n}, rank: 1 }})"),
            "Level" => format!("(Level.from {n})"),
            "u8" | "i64" => format!("{n}{name}"),
            "Duration" => format!("(micros {})", n * 750),
            "i128" => self.rng.pick(&["0i128", "1i128", "(-9223372036854775809i128)", "i128.MAX"]).to_string(),
            "u128" => self.rng.pick(&["0u128", "1u128", "9223372036854775808u128", "u128.MAX"]).to_string(),
            _ => unreachable!(),
        }
    }

    fn use_one(&mut self, name: &str, ty: &Type) {
        let other = self.value(ty);

        match self.rng.below(12) {
            0 | 1 => self.show(&format!("{name} == {other}")),
            2 => self.show(&format!("{name}.cmp {other}")),
            3 => self.show(&format!("{name} < {other}")),
            4 => self.line(&format!("{name} = {other}")),
            5 => self.show(&format!("replace &mut {name} {other}")),
            6 => {
                let list = self.value(&List(Box::new(ty.clone())));
                let list = self.new_name_of(List(Box::new(ty.clone())), &list);
                self.line(&format!("{list}.push {other}\nfor x in {list}\n  print \"#{{x:?}}\""));
                self.show(&format!("{list}.first == Some &{name}"));
                self.show(&format!("{list}.sorted"));
                self.show(&format!("{list}.get 1"));
                self.show(&format!("{list}.pop"));
            }
            7 => {
                self.count += 1;
                let map = format!("v{}", self.count);
                self.line(&format!("let mut {map}: Map<i64, {}> = Map.new", ty.name()));
                self.show(&format!("{map}.insert 1 {name}.clone"));
                self.show(&format!("{map}.insert 1 {other}"));
                self.show(&format!("{map}.get 1"));
                self.show(&format!("{map}.get 2"));
                self.show(&format!("{map}.remove 1"));
            }
            _ => match ty {
                Maybe(of) => self.use_option(name, of),
                Tried(of, error) => self.use_result(name, of, error),
                _ => self.show(&format!("{name}.clone")),
            },
        }
    }

    fn use_option(&mut self, name: &str, of: &Type) {
        let (value, other) = (self.value(of), self.value(&Maybe(Box::new(of.clone()))));
        let error = *self.rng.pick(&ERRORS);
        let why = self.simple(error);

        match self.rng.below(18) {
            0 => self.show(&format!("{name}.is_some")),
            1 => self.show(&format!("{name}.is_none")),
            2 => self.show(&format!("{name}.clone.unwrap_or {value}")),
            3 => self.show(&format!("{name}.clone.unwrap_or_else (fun () -> {value})")),
            4 => self.show(&format!("{name}.clone.map (fun x -> Some x)")),
            5 => self.show(&format!("{name}.clone.map (fun _ -> {value})")),
            6 => self.show(&format!("{name}.clone.and_then (fun _ -> {other})")),
            7 => self.show(&format!("{name}.clone.or {other}")),
            8 => self.show(&format!("{name}.take")),
            9 => {
                let ty = Tried(Box::new(of.clone()), error);
                self.new_name_of(ty, &format!("{name}.clone.ok_or {why}"));
            }
            10 => self.show(&format!("{name}.clone.filter (fun x -> x == {value})")),
            11 => self.show(&format!("{name}.clone.zip {other}")),
            12 => self.show(&format!("{name}.map (fun x -> x == {value})")),
            13 => self.line(&format!("if let Some x = &mut {name} then x = {value}")),
            14 if matches!(of, Maybe(_)) => self.show(&format!("{name}.clone.flatten")),
            14 if matches!(of, Tried(..)) => self.show(&format!("{name}.clone.transpose")),
            15 => self.line(&format!("if let Some x = {name}.clone then print \"#{{x:?}}\"")),
            16 => self.show(&format!("{name}.clone.unwrap")),
            _ => self.pattern(name, of),
        }
    }

    fn use_result(&mut self, name: &str, of: &Type, error: &'static str) {
        let (value, why) = (self.value(of), self.simple(error));
        let other = self.value(&Tried(Box::new(of.clone()), error));

        match self.rng.below(16) {
            0 => self.show(&format!("{name}.is_ok")),
            1 => self.show(&format!("{name}.is_err")),
            2 => self.show(&format!("{name}.clone.unwrap_or {value}")),
            3 => self.show(&format!("{name}.clone.unwrap_or_else (fun _ -> {value})")),
            4 => self.show(&format!("{name}.clone.map (fun x -> Some x)")),
            5 => self.show(&format!("{name}.clone.map (fun _ -> {value})")),
            6 => self.show(&format!("{name}.clone.and_then (fun _ -> {other})")),
            7 => self.show(&format!("{name}.clone.map_err (fun e -> Some e)")),
            8 => self.show(&format!("{name}.clone.or {other}")),
            9 | 10 => {
                self.new_name_of(Maybe(Box::new(of.clone())), &format!("{name}.clone.ok"));
            }
            11 if matches!(of, Maybe(_)) => self.show(&format!("{name}.clone.transpose")),
            11 if matches!(of, Tried(_, inner) if *inner == error) => self.show(&format!("{name}.clone.flatten")),
            12 => self.line(&format!("if let Ok x = &mut {name} then x = {value}")),
            13 => self.line(&format!("if let Err e = &mut {name} then e = {why}")),
            14 => self.show(&format!("{name}.clone.unwrap")),
            _ => self.pattern(name, of),
        }
    }

    /// A `match` that looks at both layers.
    fn pattern(&mut self, name: &str, of: &Type) {
        let is_maybe = self.names.iter().any(|(n, ty)| n == name && matches!(ty, Maybe(_)));
        let (full, empty) = if is_maybe { ("Some", "None") } else { ("Ok", "Err e") };
        let mut arms = match of {
            Maybe(_) => {
                vec![format!("{full} (Some x) -> print \"two #{{x:?}}\""), format!("{full} None -> print \"one\"")]
            }
            Tried(..) => vec![
                format!("{full} (Ok x) -> print \"two #{{x:?}}\""),
                format!("{full} (Err x) -> print \"one #{{x:?}}\""),
            ],
            _ => vec![format!("{full} x -> print \"one #{{x:?}}\"")],
        };
        let shown = if is_maybe { "" } else { " #{e:?}" };
        arms.push(format!("{empty} -> print \"none{shown}\""));
        let lent = self.rng.pick(&["", "&", "move "]).to_string();
        let value = if lent == "move " { format!("{name}.clone") } else { format!("{lent}{name}") };
        self.line(&format!("match {value} with\n  | {}", arms.join("\n  | ")));
    }
}
