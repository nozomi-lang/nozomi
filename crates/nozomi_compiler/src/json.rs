//! RFC 8259 JSON parser and writer, shared by the compiler and `nozomi lsp`.

use std::fmt::Write;

const MAX_DEPTH: usize = 128;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Number(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(fs) => fs.iter().find(|f| f.0 == key).map(|f| &f.1),
            _ => None,
        }
    }
    /// A field that is there and not `null`.
    pub fn has(&self, key: &str) -> Option<&Json> {
        self.get(key).filter(|x| !matches!(x, Json::Null))
    }
    /// The one field of `{"struct": …}`: its name and its value.
    pub fn only(&self) -> Option<(&str, &Json)> {
        match self {
            Json::Object(fs) => fs.first().map(|f| (f.0.as_str(), &f.1)),
            _ => None,
        }
    }
    pub fn only_mut(&mut self) -> Option<&mut Json> {
        match self {
            Json::Object(fs) => fs.first_mut().map(|f| &mut f.1),
            _ => None,
        }
    }
    /// What these keys lead to, one inside the other.
    pub fn at_mut(&mut self, keys: &[&str]) -> Option<&mut Json> {
        let Some((key, rest)) = keys.split_first() else { return Some(self) };
        let Json::Object(fs) = self else { return None };
        fs.iter_mut().find(|f| f.0 == *key)?.1.at_mut(rest)
    }
    /// Does `f` hold for this value, or for one inside it?
    pub fn any(&self, f: &impl Fn(&Json) -> bool) -> bool {
        f(self)
            || match self {
                Json::Array(xs) => xs.iter().any(|x| x.any(f)),
                Json::Object(fs) => fs.iter().any(|x| x.1.any(f)),
                _ => false,
            }
    }
    pub fn fields(self) -> Vec<(String, Json)> {
        match self {
            Json::Object(fs) => fs,
            _ => vec![],
        }
    }
    pub fn str(&self) -> Option<&str> {
        if let Json::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn number(&self) -> Option<f64> {
        match self {
            Json::Int(n) => Some(*n as f64),
            Json::Number(n) => Some(*n),
            _ => None,
        }
    }
    pub fn i64(&self) -> Option<i64> {
        match self {
            Json::Int(n) => Some(*n),
            Json::Number(n) if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 => Some(*n as i64),
            _ => None,
        }
    }
    pub fn usize(&self) -> Option<usize> {
        self.i64().and_then(|n| usize::try_from(n).ok())
    }
    pub fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }
    pub fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => _ = write!(out, "{b}"),
            Json::Int(n) => _ = write!(out, "{n}"),
            Json::Number(n) if n.is_finite() => _ = write!(out, "{n}"),
            Json::Number(_) => out.push_str("null"),
            Json::Str(s) => write_str(out, s),
            Json::Array(xs) => {
                out.push('[');

                for (i, x) in xs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }

                    x.write(out);
                }

                out.push(']');
            }
            Json::Object(fs) => {
                out.push('{');

                for (i, (key, x)) in fs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }

                    write_str(out, key);
                    out.push(':');
                    x.write(out);
                }

                out.push('}');
            }
        }
    }
    pub fn is_true(&self) -> bool {
        matches!(self, Json::Bool(true))
    }
    pub fn items(&self) -> &[Json] {
        if let Json::Array(xs) = self {
            xs
        } else {
            &[]
        }
    }
}

pub fn write_str(out: &mut String, s: &str) {
    out.push('"');

    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if c < ' ' => _ = write!(out, "\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }

    out.push('"');
}

pub fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_str(&mut out, s);
    out
}

pub fn parse(text: &str) -> Option<Json> {
    parse_nested(text, MAX_DEPTH)
}

/// For JSON with more lists and objects in each other than `parse` allows.
pub fn parse_nested(text: &str, max_depth: usize) -> Option<Json> {
    let mut p = Parser { s: text.as_bytes(), i: 0, depth: 0, max_depth };
    let v = p.value()?;
    p.space();
    (p.i == p.s.len()).then_some(v)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
    max_depth: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        while matches!(self.s.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }
    fn eat(&mut self, token: &str) -> Option<()> {
        self.space();
        self.s[self.i..].starts_with(token.as_bytes()).then(|| self.i += token.len())
    }
    fn value(&mut self) -> Option<Json> {
        self.space();

        match *self.s.get(self.i)? {
            b'n' => self.eat("null").map(|_| Json::Null),
            b't' => self.eat("true").map(|_| Json::Bool(true)),
            b'f' => self.eat("false").map(|_| Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                if self.depth >= self.max_depth {
                    return None;
                }

                self.depth += 1;
                self.i += 1;
                let mut items = Vec::new();

                if self.eat("]").is_some() {
                    self.depth -= 1;
                    return Some(Json::Array(items));
                }

                loop {
                    items.push(self.value()?);

                    if self.eat(",").is_none() {
                        self.eat("]")?;
                        self.depth -= 1;
                        return Some(Json::Array(items));
                    }
                }
            }
            b'{' => {
                if self.depth >= self.max_depth {
                    return None;
                }

                self.depth += 1;
                self.i += 1;
                let mut fields = Vec::new();

                if self.eat("}").is_some() {
                    self.depth -= 1;
                    return Some(Json::Object(fields));
                }

                loop {
                    self.space();
                    let key = self.string()?;
                    self.eat(":")?;
                    fields.push((key, self.value()?));

                    if self.eat(",").is_none() {
                        self.eat("}")?;
                        self.depth -= 1;
                        return Some(Json::Object(fields));
                    }
                }
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }
    fn number(&mut self) -> Option<Json> {
        let start = self.i;

        if self.s.get(self.i) == Some(&b'-') {
            self.i += 1;
        }

        match self.s.get(self.i)? {
            b'0' => self.i += 1,
            b'1'..=b'9' => {
                self.i += 1;

                while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
                    self.i += 1;
                }
            }
            _ => return None,
        }

        let mut is_float = false;

        if self.s.get(self.i) == Some(&b'.') {
            is_float = true;
            self.i += 1;
            let frac_start = self.i;

            while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
                self.i += 1;
            }

            if self.i == frac_start {
                return None;
            }
        }

        if matches!(self.s.get(self.i), Some(b'e' | b'E')) {
            is_float = true;
            self.i += 1;

            if matches!(self.s.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }

            let exp_start = self.i;

            while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
                self.i += 1;
            }

            if self.i == exp_start {
                return None;
            }
        }

        let text = std::str::from_utf8(&self.s[start..self.i]).ok()?;

        if !is_float {
            if let Ok(n) = text.parse::<i64>() {
                return Some(Json::Int(n));
            }
        }

        let n: f64 = text.parse().ok()?;
        n.is_finite().then_some(Json::Number(n))
    }
    fn hex(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        if self.s.get(self.i) != Some(&b'"') {
            return None;
        }

        self.i += 1;
        let mut out = Vec::new();

        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;

            match c {
                b'"' => return String::from_utf8(out).ok(),
                0x00..=0x1f => return None,
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;

                    let c = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{08}',
                        b'f' => '\u{0c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let mut n = self.hex()?;

                            if (0xD800..=0xDBFF).contains(&n) {
                                if self.s.get(self.i..self.i + 2) != Some(b"\\u") {
                                    return None;
                                }

                                self.i += 2;
                                let low = self.hex()?;

                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return None;
                                }

                                n = 0x10000 + ((n - 0xD800) << 10) + (low - 0xDC00);
                            } else if (0xDC00..=0xDFFF).contains(&n) {
                                return None;
                            }

                            char::from_u32(n)?
                        }
                        _ => return None,
                    };

                    out.extend(c.encode_utf8(&mut [0; 4]).bytes());
                }
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_writes_escapes_and_surrogate_pairs() {
        let input = r#"{"text":"a\nb\rc\td\"e\\f\/g\bh\fi\u00e9\uD83D\uDE00","n":-42,"f":1.5,"ok":true,"nil":null}"#;
        let v = parse(input).expect("valid json");
        assert_eq!(v.get("text").and_then(Json::str), Some("a\nb\rc\td\"e\\f/g\u{08}h\u{0c}i\u{e9}😀"));
        assert_eq!(v.get("n").and_then(Json::i64), Some(-42));
        assert_eq!(v.get("f").and_then(Json::number), Some(1.5));
        assert_eq!(v.get("ok"), Some(&Json::Bool(true)));
        assert_eq!(v.get("nil"), Some(&Json::Null));

        let written = v.to_json_string();
        assert_eq!(parse(&written), Some(v));
        assert_eq!(parse("1.5e2").and_then(|j| j.number()), Some(150.0));
    }

    #[test]
    fn rejects_invalid_surrogates_escapes_and_numbers() {
        for bad in [
            "",
            "   ",
            r#""unterminated"#,
            r#""bad\qescape""#,
            "\"raw\nnewline\"",
            "\"raw\tcontrol\"",
            r#""\uD800""#,
            r#""\uD83D \uDE00""#,
            r#""\uD83D\u0041""#,
            r#""\uDC00""#,
            r#""\u123""#,
            "01",
            "-01",
            "+1",
            ".5",
            "1.",
            "1e",
            "1e+",
            "[1,]",
            r#"{"a":1,}"#,
            "true false",
            "nul",
            "{1:2}",
        ] {
            assert_eq!(parse(bad), None, "should reject {bad:?}");
        }
    }

    #[test]
    fn rejects_deep_nesting_without_stack_overflow() {
        let deep_arr = "[".repeat(MAX_DEPTH + 10) + &"]".repeat(MAX_DEPTH + 10);
        assert_eq!(parse(&deep_arr), None);
        let deep_obj = r#"{"a":"#.repeat(MAX_DEPTH + 10) + "1" + &"}".repeat(MAX_DEPTH + 10);
        assert_eq!(parse(&deep_obj), None);

        let ok_arr = "[".repeat(MAX_DEPTH) + &"]".repeat(MAX_DEPTH);
        assert!(parse(&ok_arr).is_some());
    }
}
