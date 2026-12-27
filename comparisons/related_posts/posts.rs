//! Reads and writes the posts, for `simple.rs` and `fast.rs`. Rust comes with no JSON, so
//! this has a small reader for it.
use std::fmt::Write;

pub struct Post {
    pub id: String,
    pub title: String,
    pub tags: Vec<String>,
}

pub fn read_posts(path: &str) -> Result<Vec<Post>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut reader = Reader { text: &text, at: 0 };
    let all = reader.value()?;
    reader.skip_spaces();

    if reader.at < text.len() {
        return Err(format!("something after the end, at {}", reader.at));
    }

    let Value::List(items) = all else { return Err("expected a list of posts".into()) };
    items.into_iter().map(post).collect()
}

fn post(value: Value) -> Result<Post, String> {
    let Value::Object(fields) = value else { return Err("a post has to be an object".into()) };
    let (mut id, mut title, mut tags) = (None, None, None);

    for (name, value) in fields {
        match (name.as_str(), value) {
            ("_id", Value::Text(text)) => id = Some(text),
            ("title", Value::Text(text)) => title = Some(text),
            ("tags", Value::List(items)) => tags = Some(items),
            _ => {}
        }
    }

    let text_of = |tag| if let Value::Text(text) = tag { Ok(text) } else { Err("a tag that isn't text") };
    Ok(Post {
        id: id.ok_or("a post without an `_id`")?,
        title: title.ok_or("a post without a title")?,
        tags: tags.ok_or("a post without tags")?.into_iter().map(text_of).collect::<Result<_, _>>()?,
    })
}

enum Value {
    Text(String),
    List(Vec<Value>),
    Object(Vec<(String, Value)>),
    /// A number, `true`, `false` or `null`.
    Other,
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn problem<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at {}", self.at))
    }

    fn skip_spaces(&mut self) {
        let rest = &self.text.as_bytes()[self.at..];
        self.at += rest.iter().take_while(|b| matches!(b, b' ' | b'\n' | b'\r' | b'\t')).count();
    }

    /// Goes past this byte, if it is the next one after the spaces.
    fn takes(&mut self, byte: u8) -> bool {
        self.skip_spaces();
        let is_next = self.text.as_bytes().get(self.at) == Some(&byte);
        self.at += usize::from(is_next);
        is_next
    }

    fn value(&mut self) -> Result<Value, String> {
        if self.takes(b'"') {
            return self.string().map(Value::Text);
        }

        if self.takes(b'[') {
            return self.items(b']', |r| r.value()).map(Value::List);
        }

        if self.takes(b'{') {
            let field = |r: &mut Self| {
                if !r.takes(b'"') {
                    return r.problem("expected a name");
                }

                let name = r.string()?;
                if r.takes(b':') {
                    Ok((name, r.value()?))
                } else {
                    r.problem("expected a `:`")
                }
            };
            return self.items(b'}', field).map(Value::Object);
        }

        let rest = &self.text[self.at..];
        let word = rest.split(|c: char| matches!(c, ',' | ']' | '}') || c.is_whitespace()).next().unwrap_or("");

        if !matches!(word, "true" | "false" | "null") && word.parse::<f64>().is_err() {
            return self.problem("expected a value");
        }

        self.at += word.len();
        Ok(Value::Other)
    }

    fn items<T>(&mut self, end: u8, one: impl Fn(&mut Self) -> Result<T, String>) -> Result<Vec<T>, String> {
        let mut items = Vec::new();

        if self.takes(end) {
            return Ok(items);
        }

        loop {
            items.push(one(self)?);

            if self.takes(end) {
                return Ok(items);
            }

            if !self.takes(b',') {
                return self.problem("expected a `,`");
            }
        }
    }

    /// The rest of a text, after its first quote.
    fn string(&mut self) -> Result<String, String> {
        let mut out = String::new();

        loop {
            let rest = &self.text[self.at..];
            let Some(end) = rest.find(|c| c == '"' || c == '\\' || c < ' ') else { return self.problem("no end") };
            out.push_str(&rest[..end]);
            self.at += end + 1;

            match rest.as_bytes()[end] {
                b'"' => return Ok(out),
                b'\\' => out.push(self.escape()?),
                _ => return self.problem("a control character"),
            }
        }
    }

    fn escape(&mut self) -> Result<char, String> {
        let Some(c) = self.text[self.at..].chars().next() else { return self.problem("no end") };
        self.at += c.len_utf8();

        Ok(match c {
            '"' | '\\' | '/' => c,
            'b' => '\u{8}',
            'f' => '\u{c}',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => {
                let mut code = self.unit()?;

                // Two of them are one character beyond the first 65,536.
                if (0xd800..0xdc00).contains(&code) && self.text[self.at..].starts_with("\\u") {
                    self.at += 2;
                    let second = self.unit()?;

                    if !(0xdc00..0xe000).contains(&second) {
                        return self.problem("half of a character");
                    }

                    code = 0x10000 + ((code - 0xd800) << 10) + (second - 0xdc00);
                }

                char::from_u32(code).ok_or("half of a character")?
            }
            _ => return self.problem("a wrong escape"),
        })
    }

    fn unit(&mut self) -> Result<u32, String> {
        let digits = self.text.get(self.at..self.at + 4).unwrap_or("");
        let Ok(code) = u32::from_str_radix(digits, 16) else { return self.problem("expected four digits") };
        self.at += 4;
        Ok(code)
    }
}

/// Each post with those that `related` has for it, by their places in `posts`.
pub fn write_related(path: &str, posts: &[Post], related: &[Vec<usize>]) -> std::io::Result<()> {
    let ids: Vec<String> = posts.iter().map(|post| quoted(&post.id)).collect();
    let tags: Vec<String> = posts.iter().map(|post| list_of(post.tags.iter().map(|tag| quoted(tag)))).collect();
    let shown = |(i, post): (usize, &Post)| {
        format!("{{\"_id\":{},\"title\":{},\"tags\":{}}}", ids[i], quoted(&post.title), tags[i])
    };
    let shown: Vec<String> = posts.iter().enumerate().map(shown).collect();
    let mut out = String::from("[");

    for (i, places) in related.iter().enumerate() {
        let start = if i == 0 { "" } else { ",\n" };
        let found = list_of(places.iter().map(|place| &shown[*place]));
        let _ = write!(out, "{start}{{\"_id\":{},\"tags\":{},\"related\":{found}}}", ids[i], tags[i]);
    }

    out.push_str("]\n");
    std::fs::write(path, out)
}

fn list_of(items: impl Iterator<Item = impl AsRef<str>>) -> String {
    let mut out = String::from("[");

    for (i, item) in items.enumerate() {
        out.push_str(if i == 0 { "" } else { "," });
        out.push_str(item.as_ref());
    }

    out.push(']');
    out
}

fn quoted(text: &str) -> String {
    let mut out = String::from("\"");

    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            _ if c < ' ' => _ = write!(out, "\\u{:04x}", c as u32),
            _ => out.push(c),
        }
    }

    out.push('"');
    out
}
