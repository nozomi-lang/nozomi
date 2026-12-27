//! The names that `rustc` gives to functions in a program, such as
//! `_RNvNtCs6s6vOFra1WD_14nozomi_program2nz5flush`, read back as paths. The format is in the
//! "v0 Symbol Format" chapter of the `rustc` book.

/// `["nozomi_program", "nz", "flush"]`. Type arguments are left out. Nothing for a name that has
/// another format, such as one of C.
pub(super) fn path(symbol: &str) -> Option<Vec<String>> {
    // A Mac puts another `_` before each symbol.
    let text = symbol.strip_prefix("__R").or(symbol.strip_prefix("_R"))?;
    Reader { text, at: 0, depth: 0 }.path()
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn eat(&mut self, c: char) -> bool {
        let is_next = self.peek() == Some(c);
        self.at += is_next as usize;
        is_next
    }

    /// A number up to its `_`, where nothing is 0: `_`, `0_`, `1_`, …
    fn base_62(&mut self) -> Option<usize> {
        if self.eat('_') {
            return Some(0);
        }

        let mut n: usize = 0;

        loop {
            let digit = match self.next()? {
                '_' => return n.checked_add(1),
                c @ '0'..='9' => c as usize - '0' as usize,
                c @ 'a'..='z' => c as usize - 'a' as usize + 10,
                c @ 'A'..='Z' => c as usize - 'A' as usize + 36,
                _ => return None,
            };
            n = n.checked_mul(62)?.checked_add(digit)?;
        }
    }

    /// Such a number, if this letter is before it.
    fn numbered(&mut self, letter: char) -> Option<()> {
        if self.eat(letter) {
            self.base_62()?;
        }

        Some(())
    }

    fn name(&mut self) -> Option<&'a str> {
        self.numbered('s')?;
        self.plain_name()
    }

    fn plain_name(&mut self) -> Option<&'a str> {
        self.eat('u');
        let digits = self.text[self.at..].chars().take_while(char::is_ascii_digit).count();
        // `0` stands alone, so that the name after it can start with a digit.
        let digits = if self.peek() == Some('0') { 1 } else { digits };
        let length: usize = self.text[self.at..self.at + digits].parse().ok()?;
        self.at += digits;
        self.eat('_');
        let name = self.text.get(self.at..self.at + length)?;
        self.at += length;
        Some(name)
    }

    /// Reads something that was written before: `B` and its place.
    fn again<T>(&mut self, read: impl Fn(&mut Self) -> Option<T>) -> Option<T> {
        let at = self.base_62()?;

        // A broken name could lead to itself.
        if at >= self.at || self.depth > 100 {
            return None;
        }

        read(&mut Reader { text: self.text, at, depth: self.depth + 1 })
    }

    fn path(&mut self) -> Option<Vec<String>> {
        match self.next()? {
            'C' => Some(vec![self.name()?.to_string()]),
            // A method without a trait, and one of a trait.
            kind @ ('M' | 'X') => {
                self.numbered('s')?;
                self.path()?;
                let ty = self.ty()?;

                if kind == 'X' {
                    self.path()?;
                }

                Some(vec![ty])
            }
            'Y' => {
                let ty = self.ty()?;
                self.path()?;
                Some(vec![ty])
            }
            'N' => {
                let kind = self.next()?;
                let mut path = self.path()?;
                path.push(match (kind, self.name()?) {
                    ('C', _) => "{closure}".into(),
                    (_, "") => "{part}".into(),
                    (_, name) => name.into(),
                });
                Some(path)
            }
            'I' => {
                let path = self.path()?;
                self.until_end(Self::argument)?;
                Some(path)
            }
            'B' => self.again(Self::path),
            _ => None,
        }
    }

    fn until_end<T>(&mut self, read: impl Fn(&mut Self) -> Option<T>) -> Option<()> {
        while !self.eat('E') {
            read(self)?;
        }

        Some(())
    }

    fn argument(&mut self) -> Option<()> {
        if self.peek() == Some('L') {
            return self.numbered('L');
        }

        if self.eat('K') {
            return self.constant();
        }

        self.ty().map(|_| ())
    }

    fn constant(&mut self) -> Option<()> {
        if self.eat('p') {
            return Some(());
        }

        if self.eat('B') {
            return self.again(Self::constant);
        }

        self.ty()?;
        while self.next()? != '_' {}
        Some(())
    }

    /// The short name of a type.
    fn ty(&mut self) -> Option<String> {
        let name = match self.peek()? {
            'a' => "i8",
            'b' => "bool",
            'c' => "char",
            'd' => "f64",
            'e' => "str",
            'f' => "f32",
            'h' => "u8",
            'i' => "isize",
            'j' => "usize",
            'l' => "i32",
            'm' => "u32",
            'n' => "i128",
            'o' => "u128",
            's' => "i16",
            't' => "u16",
            'u' => "()",
            'x' => "i64",
            'y' => "u64",
            'z' => "!",
            'p' | 'v' => "_",
            _ => return self.made_type(),
        };
        self.at += 1;
        Some(name.into())
    }

    fn made_type(&mut self) -> Option<String> {
        if matches!(self.peek()?, 'C' | 'M' | 'X' | 'Y' | 'N' | 'I') {
            return self.path()?.pop();
        }

        match self.next()? {
            'A' => {
                let item = self.ty()?;
                self.constant()?;
                Some(format!("[{item}; _]"))
            }
            'S' => Some(format!("[{}]", self.ty()?)),
            'T' => self.until_end(Self::ty).map(|()| "(…)".into()),
            'R' | 'Q' => {
                self.numbered('L')?;
                self.ty()
            }
            'P' | 'O' => Some(format!("*{}", self.ty()?)),
            'F' => {
                self.numbered('G')?;
                self.eat('U');

                if self.eat('K') && !self.eat('C') {
                    self.plain_name()?;
                }

                self.until_end(Self::ty)?;
                self.ty()?;
                Some("fn".into())
            }
            'D' => {
                self.numbered('G')?;
                self.until_end(Self::bound)?;
                self.numbered('L')?;
                Some("dyn".into())
            }
            'B' => self.again(Self::ty),
            _ => None,
        }
    }

    /// A trait of a `dyn`, with the types that it says.
    fn bound(&mut self) -> Option<()> {
        self.path()?;

        while self.eat('p') {
            self.plain_name()?;
            self.ty()?;
        }

        Some(())
    }
}

#[test]
fn it_reads_the_names_of_rust() {
    let read = |symbol| path(symbol).map(|p| p.join("::")).unwrap_or_default();

    assert_eq!(read("__RNvCs6s6vOFra1WD_14nozomi_program7main_01"), "nozomi_program::main_01");
    assert_eq!(read("_RINvNtCs6s6vOFra1WD_14nozomi_program2nz5allochEB4_"), "nozomi_program::nz::alloc");
    assert_eq!(read("_RNvMs1Z_NtCs6s6vOFra1WD_14nozomi_program2nzNtB6_6Blocks9give_list"), "Blocks::give_list");
    assert_eq!(
        read("_RNCNvNtCs6s6vOFra1WD_14nozomi_program2nz11show_panics0B5_"),
        "nozomi_program::nz::show_panics::{closure}"
    );
    assert_eq!(read("_RINvXs34_NtCs6s6vOFra1WD_14nozomi_program2nzjNtB7_6Number8truncatexEB9_"), "usize::truncate");
    let arc = "_RNvMsn_NtCsknDr5v74dwp_5alloc4syncINtB5_3ArcINtNtNtCslElat0oqjV8_3std6thread9lifecycle6PacketuEE9drop_slowCs6s6vOFra1WD_14nozomi_program";
    assert_eq!(read(arc), "Arc::drop_slow");

    for other in ["_memcpy", "_malloc", "_RNvB_1a", "_RNvC99a", "_R", "LBB7_1"] {
        assert_eq!(read(other), "", "{other}");
    }
}
