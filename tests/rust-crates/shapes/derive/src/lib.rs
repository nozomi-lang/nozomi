//! The derives of `shapes`, without the crates that others use for them.

use proc_macro::{Delimiter, TokenStream, TokenTree};

/// One without a trait, which the docs of `shapes` don't list.
#[proc_macro_derive(Silent)]
pub fn silent(_: TokenStream) -> TokenStream {
    TokenStream::new()
}

/// Says that a type is one of those with `Described`, which every type has.
#[proc_macro_derive(Described)]
pub fn described(_: TokenStream) -> TokenStream {
    TokenStream::new()
}

#[proc_macro_derive(Part)]
pub fn part(input: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let word = |t: &TokenTree, w: &str| matches!(t, TokenTree::Ident(i) if i.to_string() == w);
    let at = tokens.iter().position(|t| word(t, "struct") || word(t, "enum")).expect("a type");
    let name = tokens[at + 1].to_string();
    let Some(TokenTree::Group(body)) = tokens.last() else { panic!("a type with fields") };
    let parts = split(body.stream());
    let (shown, blank) = if word(&tokens[at], "struct") {
        let fields: Vec<String> = parts.iter().map(|p| field(p)).collect();
        let (made, seen) = made(&name, &fields, true);
        (format!("let {made} = self; {seen}"), blank(&name, &fields, true))
    } else {
        let mut arms = String::new();
        let mut blanks = Vec::new();
        for v in &parts {
            let of = format!("{name}::{}", v[0]);
            let (fields, is_record) = match v.get(1) {
                Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace => {
                    (split(g.stream()).iter().map(|p| field(p)).collect(), true)
                }
                Some(TokenTree::Group(g)) => ((0..split(g.stream()).len()).map(|i| format!("p{i}")).collect(), false),
                _ => (vec![], true),
            };
            let (made, seen) = made(&of, &fields, is_record);
            arms += &format!("{made} => {seen},");
            blanks.push(self::blank(&of, &fields, is_record));
        }
        (format!("match self {{ {arms} }}"), blanks.remove(0))
    };
    format!(
        "impl ::shapes::Part for {name} {{
            fn shown(&self) -> String {{ {shown} }}
            fn blank() -> Self {{ {blank} }}
        }}"
    )
    .parse()
    .unwrap()
}

/// Gives an enum without fields the trait `IntoEvery`, as `EnumIter` of `strum` does with its
/// `IntoEnumIterator`.
#[proc_macro_derive(Every)]
pub fn every(input: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let at = tokens.iter().position(|t| matches!(t, TokenTree::Ident(i) if i.to_string() == "enum")).expect("an enum");
    let name = tokens[at + 1].to_string();
    let Some(TokenTree::Group(body)) = tokens.last() else { panic!("an enum with variants") };
    let variants = split(body.stream()).into_iter().filter(|v| !v.is_empty());
    let variants: String = variants.map(|v| format!("{name}::{}, ", v.last().unwrap())).collect();
    format!(
        "impl ::shapes::every::IntoEvery for {name} {{
            type Every = ::std::vec::IntoIter<Self>;
            fn every() -> Self::Every {{ ::std::vec![{variants}].into_iter() }}
        }}"
    )
    .parse()
    .unwrap()
}

/// Reads a variant by its name, as `EnumString` of `strum` does.
#[proc_macro_derive(EnumString)]
pub fn enum_string(input: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let at = tokens.iter().position(|t| matches!(t, TokenTree::Ident(i) if i.to_string() == "enum")).expect("an enum");
    let name = tokens[at + 1].to_string();
    let Some(TokenTree::Group(body)) = tokens.last() else { panic!("an enum with variants") };
    let variants = split(body.stream()).into_iter().filter(|v| !v.is_empty());
    let variants: String = variants
        .map(|v| v.last().unwrap().to_string())
        .map(|v| format!("{:?} => ::std::result::Result::Ok({name}::{v}), ", v.trim_start_matches("V_")))
        .collect();
    format!(
        "impl ::std::str::FromStr for {name} {{
            type Err = ::shapes::names::NoSuchName;
            fn from_str(text: &str) -> ::std::result::Result<Self, Self::Err> {{
                match text {{ {variants} _ => ::std::result::Result::Err(::shapes::names::NoSuchName) }}
            }}
        }}"
    )
    .parse()
    .unwrap()
}

/// The names of the fields of a struct, and its own name.
fn fields_of(input: TokenStream) -> (String, Vec<String>) {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let at = tokens.iter().position(|t| matches!(t, TokenTree::Ident(i) if i.to_string() == "struct")).expect("a struct");
    let Some(TokenTree::Group(body)) = tokens.last() else { panic!("a struct with names for its fields") };
    let fields = split(body.stream()).into_iter().filter(|f| !f.is_empty());
    let named = fields.map(|f| {
        let colon = f.iter().position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ':')).expect("a type");
        f[colon - 1].to_string()
    });
    (tokens[at + 1].to_string(), named.collect())
}

/// `a + b` adds each field up, as `Add` of `derive_more` does.
#[proc_macro_derive(Add)]
pub fn add(input: TokenStream) -> TokenStream {
    let (name, fields) = fields_of(input);
    let sums: String = fields.iter().map(|f| format!("{f}: self.{f} + other.{f}, ")).collect();
    format!(
        "impl ::std::ops::Add for {name} {{
            type Output = Self;
            fn add(self, other: Self) -> Self {{ {name} {{ {sums} }} }}
        }}"
    )
    .parse()
    .unwrap()
}
#[proc_macro_derive(AddAssign)]
pub fn add_assign(input: TokenStream) -> TokenStream {
    let (name, fields) = fields_of(input);
    let sums: String = fields.iter().map(|f| format!("self.{f} += other.{f}; ")).collect();
    format!("impl ::std::ops::AddAssign for {name} {{ fn add_assign(&mut self, other: Self) {{ {sums} }} }}")
        .parse()
        .unwrap()
}
#[proc_macro_derive(Neg)]
pub fn neg(input: TokenStream) -> TokenStream {
    let (name, fields) = fields_of(input);
    let parts: String = fields.iter().map(|f| format!("{f}: -self.{f}, ")).collect();
    format!(
        "impl ::std::ops::Neg for {name} {{
            type Output = Self;
            fn neg(self) -> Self {{ {name} {{ {parts} }} }}
        }}"
    )
    .parse()
    .unwrap()
}
/// `a * 2.0`: the number is the type of the fields.
#[proc_macro_derive(Mul)]
pub fn mul(input: TokenStream) -> TokenStream {
    let (name, fields) = fields_of(input);
    let parts: String = fields.iter().map(|f| format!("{f}: self.{f} * by, ")).collect();
    format!(
        "impl ::std::ops::Mul<f64> for {name} {{
            type Output = Self;
            fn mul(self, by: f64) -> Self {{ {name} {{ {parts} }} }}
        }}"
    )
    .parse()
    .unwrap()
}

/// Gives a struct its `Default`, as the derive of `smart_default` does.
#[proc_macro_derive(Filled)]
pub fn filled(input: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let at = tokens.iter().position(|t| matches!(t, TokenTree::Ident(i) if i.to_string() == "struct")).expect("a struct");
    let name = tokens[at + 1].to_string();
    let Some(TokenTree::Group(body)) = tokens.last() else { panic!("a struct with fields") };
    let fields = split(body.stream());
    let fields: String = fields.iter().map(|f| format!("{}: ::std::default::Default::default(), ", field(f))).collect();
    format!("impl ::std::default::Default for {name} {{ fn default() -> Self {{ {name} {{ {fields} }} }} }}").parse().unwrap()
}
/// Gives a struct its trait and also a `Default`, as `prost::Message` does.
#[proc_macro_derive(Emptied)]
pub fn emptied(input: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = input.clone().into_iter().collect();
    let at = tokens.iter().position(|t| matches!(t, TokenTree::Ident(i) if i.to_string() == "struct")).expect("a struct");
    let own: TokenStream = format!("impl ::shapes::usual::Emptied for {} {{}}", tokens[at + 1]).parse().unwrap();
    filled(input).into_iter().chain(own).collect()
}

/// What stands between the commas.
fn split(tokens: TokenStream) -> Vec<Vec<TokenTree>> {
    let (mut out, mut depth) = (vec![vec![]], 0);
    for t in tokens {
        match &t {
            TokenTree::Punct(p) if p.as_char() == '<' => depth += 1,
            TokenTree::Punct(p) if p.as_char() == '>' => depth -= 1,
            TokenTree::Punct(p) if p.as_char() == ',' && depth == 0 => {
                out.push(vec![]);
                continue;
            }
            _ => {}
        }
        out.last_mut().unwrap().push(t);
    }
    out.retain(|part| !part.is_empty());
    out
}
/// The name before the first `:`.
fn field(tokens: &[TokenTree]) -> String {
    let colon = tokens.iter().position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ':')).unwrap();
    tokens[colon - 1].to_string()
}
fn made(of: &str, fields: &[String], is_record: bool) -> (String, String) {
    let all = fields.join(", ");
    let pattern = if is_record { format!("{of} {{ {all} }}") } else { format!("{of}({all})") };
    let label = |f: &String| if is_record { format!("{}:", f.trim_start_matches("r#")) } else { String::new() };
    let shown: Vec<String> = fields.iter().map(|f| format!("\"{}\".to_string() + &::shapes::Part::shown({f})", label(f))).collect();
    (pattern, format!("[\"{of}\".to_string(), {}].join(\" \")", shown.join(", ")))
}
fn blank(of: &str, fields: &[String], is_record: bool) -> String {
    let blank = "::shapes::Part::blank()";
    let parts: Vec<String> =
        fields.iter().map(|f| if is_record { format!("{f}: {blank}") } else { blank.to_string() }).collect();
    if is_record { format!("{of} {{ {} }}", parts.join(", ")) } else { format!("{of}({})", parts.join(", ")) }
}

/// `#[error("no {0}")]` above each variant is its text, as in `thiserror`.
#[proc_macro_derive(Error, attributes(error))]
pub fn error(input: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = input.into_iter().collect();
    let at = tokens.iter().position(|t| matches!(t, TokenTree::Ident(i) if i.to_string() == "enum")).expect("an enum");
    let name = tokens[at + 1].to_string();
    let Some(TokenTree::Group(body)) = tokens.last() else { panic!("an enum with variants") };
    let mut arms = String::new();
    for v in split(body.stream()) {
        let Some(TokenTree::Group(attribute)) = v.get(1) else { panic!("a variant without `#[error]`") };
        let Some(TokenTree::Group(text)) = attribute.stream().into_iter().nth(1) else { panic!("no text") };
        let count = if let Some(TokenTree::Group(g)) = v.get(3) { split(g.stream()).len() } else { 0 };
        let fields = (0..count).map(|i| format!("p{i}")).collect::<Vec<_>>().join(", ");
        let pattern = if count == 0 { String::new() } else { format!("({fields})") };
        arms += &format!("{name}::{}{pattern} => write!(f, {}, {fields}),", v[2], text.stream());
    }
    format!(
        "impl ::std::fmt::Display for {name} {{
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {{ match self {{ {arms} }} }}
        }}
        impl ::std::error::Error for {name} {{}}"
    )
    .parse()
    .unwrap()
}
