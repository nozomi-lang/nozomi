//! The Nozomi lexer: source text into tokens, trivia and errors.
//!
//! Every byte of the source is covered by exactly one token or one trivia
//! span, which is what makes the syntax tree lossless. Whitespace and
//! comments are trivia; they never reach the parser except as the gap
//! information the spacing rules need.

/// A keyword of the language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keyword {
    Let,
    Rec,
    Mut,
    And,
    Use,
    Struct,
    Enum,
    Trait,
    Impl,
    Const,
    Type,
    Val,
    Match,
    With,
    When,
    If,
    Then,
    Else,
    For,
    While,
    In,
    Par,
    Fun,
    Function,
    Return,
    Continue,
    Move,
    Unsafe,
    Async,
    Await,
    Try,
    True,
    False,
}

impl Keyword {
    pub fn text(self) -> &'static str {
        match self {
            Keyword::Let => "let",
            Keyword::Rec => "rec",
            Keyword::Mut => "mut",
            Keyword::And => "and",
            Keyword::Use => "use",
            Keyword::Struct => "struct",
            Keyword::Enum => "enum",
            Keyword::Trait => "trait",
            Keyword::Impl => "impl",
            Keyword::Const => "const",
            Keyword::Type => "type",
            Keyword::Val => "val",
            Keyword::Match => "match",
            Keyword::With => "with",
            Keyword::When => "when",
            Keyword::If => "if",
            Keyword::Then => "then",
            Keyword::Else => "else",
            Keyword::For => "for",
            Keyword::While => "while",
            Keyword::In => "in",
            Keyword::Par => "par",
            Keyword::Fun => "fun",
            Keyword::Function => "function",
            Keyword::Return => "return",
            Keyword::Continue => "continue",
            Keyword::Move => "move",
            Keyword::Unsafe => "unsafe",
            Keyword::Async => "async",
            Keyword::Await => "await",
            Keyword::Try => "try",
            Keyword::True => "true",
            Keyword::False => "false",
        }
    }

    pub fn of(text: &str) -> Option<Keyword> {
        use Keyword::*;
        Some(match text {
            "let" => Let,
            "rec" => Rec,
            "mut" => Mut,
            "and" => And,
            "use" => Use,
            "struct" => Struct,
            "enum" => Enum,
            "trait" => Trait,
            "impl" => Impl,
            "const" => Const,
            "type" => Type,
            "val" => Val,
            "match" => Match,
            "with" => With,
            "when" => When,
            "if" => If,
            "then" => Then,
            "else" => Else,
            "for" => For,
            "while" => While,
            "in" => In,
            "par" => Par,
            "fun" => Fun,
            "function" => Function,
            "return" => Return,
            "continue" => Continue,
            "move" => Move,
            "unsafe" => Unsafe,
            "async" => Async,
            "await" => Await,
            "try" => Try,
            "true" => True,
            "false" => False,
            _ => return None,
        })
    }
}

/// A punctuation token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Punct {
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Dot,
    Colon,
    ColonColon,
    Arrow,
    Semicolon,
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    PercentAssign,
    Plus,
    Minus,
    Star,
    StarPercent,
    Slash,
    Percent,
    PlusPercent,
    MinusPercent,
    Bang,
    Amp,
    DoubleAmp,
    Pipe,
    PipeArrow,
    Caret,
    ShiftLeft,
    ShiftLeftPercent,
    ShiftRight,
    EqEq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
    Tilde,
    Question,
    Hash,
    At,
}

impl Punct {
    pub fn text(self) -> &'static str {
        match self {
            Punct::LParen => "(",
            Punct::RParen => ")",
            Punct::LBracket => "[",
            Punct::RBracket => "]",
            Punct::LBrace => "{",
            Punct::RBrace => "}",
            Punct::Comma => ",",
            Punct::Dot => ".",
            Punct::Colon => ":",
            Punct::ColonColon => "::",
            Punct::Arrow => "->",
            Punct::Semicolon => ";",
            Punct::Assign => "=",
            Punct::PlusAssign => "+=",
            Punct::MinusAssign => "-=",
            Punct::StarAssign => "*=",
            Punct::SlashAssign => "/=",
            Punct::PercentAssign => "%=",
            Punct::Plus => "+",
            Punct::Minus => "-",
            Punct::Star => "*",
            Punct::StarPercent => "*%",
            Punct::Slash => "/",
            Punct::Percent => "%",
            Punct::PlusPercent => "+%",
            Punct::MinusPercent => "-%",
            Punct::Bang => "!",
            Punct::Amp => "&",
            Punct::DoubleAmp => "&&",
            Punct::Pipe => "|",
            Punct::PipeArrow => "|>",
            Punct::Caret => "^",
            Punct::ShiftLeft => "<<",
            Punct::ShiftLeftPercent => "<<%",
            Punct::ShiftRight => ">>",
            Punct::EqEq => "==",
            Punct::NotEq => "!=",
            Punct::Lt => "<",
            Punct::LtEq => "<=",
            Punct::Gt => ">",
            Punct::GtEq => ">=",
            Punct::Tilde => "~",
            Punct::Question => "?",
            Punct::Hash => "#",
            Punct::At => "@",
        }
    }
}

/// What a token is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Ident,
    Literal,
    Lifetime,
    Keyword(Keyword),
    Punct(Punct),
}

/// One lexed token.
#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    /// Byte range of the token in the source.
    pub range: std::ops::Range<usize>,
    /// 1-based line the token starts on.
    pub line: u32,
    /// True when the token spans a line break (multi-line strings).
    pub multiline: bool,
}

impl Token {
    pub fn text<'a>(&self, source: &'a str) -> &'a str {
        &source[self.range.clone()]
    }

    /// True when this token touches the previous one (no gap at all).
    pub fn touches(&self, prev: &Token) -> bool {
        self.range.start == prev.range.end && !self.multiline && !prev.multiline
    }
}

/// What a trivia span is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriviaKind {
    Whitespace,
    LineComment,
    DocComment,
    BlockComment,
}

impl TriviaKind {
    pub fn is_comment(self) -> bool {
        self != TriviaKind::Whitespace
    }
}

/// One trivia span (whitespace or comment).
#[derive(Debug, Clone)]
pub struct Trivia {
    pub kind: TriviaKind,
    pub range: std::ops::Range<usize>,
}

/// A lexing error: unexpected character or unterminated literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub range: std::ops::Range<usize>,
    pub message: String,
    /// What to write instead of `range`, if that is known.
    pub instead: Option<String>,
}

/// The lexed source: tokens, trivia, errors and line offsets.
#[derive(Debug)]
pub struct Lexed {
    pub source: String,
    pub tokens: Vec<Token>,
    pub trivia: Vec<Trivia>,
    pub errors: Vec<LexError>,
    /// Byte offset of the start of each 1-based line; `lines[i]` is line i+1.
    pub lines: Vec<usize>,
}

impl Lexed {
    /// The 0-based indentation column of the line `token` starts. A block
    /// comment before the token counts as part of the line.
    /// The line a token ends on: a text can span several.
    pub fn last_line(&self, token: &Token) -> u32 {
        let breaks = if token.multiline { token.text(&self.source).matches('\n').count() } else { 0 };
        token.line + breaks as u32
    }

    pub fn line_indent(&self, token: &Token) -> u32 {
        let line_start = self.lines[(token.line - 1) as usize];
        let before = &self.source[line_start..token.range.start];
        before.bytes().take_while(|c| matches!(c, b' ' | b'\t')).count() as u32
    }
}

/// Is this byte a valid identifier start? ASCII letters, `_`, and any
/// non-ASCII byte, which covers UTF-8 letters such as `é`.
fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}

/// Is this byte a valid identifier continuation?
fn is_ident_continue(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

/// Where the `"` of a text is that starts at `at`, after its first `"`.
fn text_end(bytes: &[u8], mut at: usize) -> usize {
    while at < bytes.len() && bytes[at] != b'"' {
        at = match bytes[at] {
            b'\\' => at + 2,
            b'#' if bytes.get(at + 1) == Some(&b'{') => hole_end(bytes, at + 2) + 1,
            _ => at + 1,
        };
    }

    at.min(bytes.len())
}

/// Where the `}` of a hole is that starts at `at`, after its `#{`.
pub fn hole_end(bytes: &[u8], mut at: usize) -> usize {
    let start = at;
    let mut depth = 1;

    while at < bytes.len() {
        at = match bytes[at] {
            b'"' if is_raw(&bytes[start..at]) => {
                let len = bytes[at + 1..].iter().position(|&b| b == b'"');
                len.map_or(bytes.len(), |len| at + 1 + len)
            }
            b'"' => text_end(bytes, at + 1),
            // `'"'` and `'}'`.
            b'\'' if bytes.get(at + 2) == Some(&b'\'') => at + 2,
            b'\\' => at + 1,
            b'{' => {
                depth += 1;
                at
            }
            b'}' => {
                depth -= 1;

                if depth == 0 {
                    return at;
                }

                at
            }
            _ => at,
        } + 1;
    }

    bytes.len()
}

/// Does the `r` of `r"C:\"` come last here?
fn is_raw(before: &[u8]) -> bool {
    match before {
        [.., b, b'r'] => !is_ident_continue(*b),
        _ => before == b"r",
    }
}

/// Lex `source`.
pub fn lex(source: &str) -> Lexed {
    Lexer::new(source).run()
}

struct Lexer<'a> {
    source: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: u32,
    tokens: Vec<Token>,
    trivia: Vec<Trivia>,
    errors: Vec<LexError>,
    lines: Vec<usize>,
    /// Angle-bracket depth: greater than zero while a generic list is open.
    /// Inside a list every `>` closes one level and never joins with its
    /// neighbour, which is what splits `>>` into two `>`.
    angle_depth: u32,
    /// Bracket depth, so a generic list can span lines inside `( [ {`.
    bracket_depth: u32,
}

impl<'a> Lexer<'a> {
    fn new(source: &'a str) -> Lexer<'a> {
        Lexer {
            source,
            bytes: source.as_bytes(),
            pos: 0,
            line: 1,
            tokens: Vec::new(),
            trivia: Vec::new(),
            errors: Vec::new(),
            lines: vec![0],
            angle_depth: 0,
            bracket_depth: 0,
        }
    }

    fn run(mut self) -> Lexed {
        while self.pos < self.bytes.len() {
            self.step();
        }

        Lexed {
            source: self.source.to_string(),
            tokens: self.tokens,
            trivia: self.trivia,
            errors: self.errors,
            lines: self.lines,
        }
    }

    fn bump(&mut self) -> u8 {
        let byte = self.bytes[self.pos];
        self.pos += 1;

        if byte == b'\n' {
            self.line += 1;
            self.lines.push(self.pos);

            // Outside brackets a generic list does not span lines, so a stray
            // `<` in an expression cannot leak its depth into the next line.
            if self.bracket_depth == 0 {
                self.angle_depth = 0;
            }
        }

        byte
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    /// Consume one whole character and return it.
    fn next_char(&mut self) -> Option<char> {
        let c = self.source[self.pos..].chars().next()?;

        for _ in 0..c.len_utf8() {
            self.bump();
        }

        Some(c)
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    fn step(&mut self) {
        let start = self.pos;

        match self.peek() {
            None => {}
            Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n') => self.lex_whitespace(start),
            Some(b'/') if self.peek_at(1) == Some(b'/') => self.lex_comment(start),
            // `#!/usr/bin/env -S nozomi run`, for the system.
            Some(b'#') if start == 0 && self.peek_at(1) == Some(b'!') => self.lex_comment(start),
            Some(b'/') if self.peek_at(1) == Some(b'*') => self.lex_block_comment(start),
            Some(b'"') if self.source[start..].starts_with("\"\"\"") => self.lex_triple_quotes(start),
            Some(b'"') => self.lex_string(start),
            Some(b'b') if self.peek_at(1) == Some(b'"') => {
                self.bump();
                self.lex_string(start)
            }
            // `r"…"` is a raw string literal (regexes, paths), one
            // token like any other string.
            Some(b'r') if self.peek_at(1) == Some(b'"') => {
                self.bump();
                self.lex_raw_string(start)
            }
            Some(b'r') if self.source[start + 1..].trim_start_matches('#').starts_with('"') => {
                self.lex_text_of_rust(start)
            }
            Some(b'\'') => self.lex_quote(start),
            Some(b'`') => self.lex_backtick(start),
            Some(b'0') if matches!(self.peek_at(1), Some(b'x') | Some(b'X')) => self.lex_number(start),
            Some(c) if c.is_ascii_digit() => self.lex_number(start),
            Some(c) if is_ident_start(c) => self.lex_ident(start),
            _ => self.lex_punct(start),
        }
    }

    fn lex_whitespace(&mut self, start: usize) {
        while matches!(self.peek(), Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n')) {
            self.bump();
        }

        self.trivia.push(Trivia { kind: TriviaKind::Whitespace, range: start..self.pos });
    }

    fn lex_comment(&mut self, start: usize) {
        let doc = self.source[start..].starts_with("///");

        while let Some(c) = self.peek() {
            if c == b'\n' {
                break;
            }

            self.bump();
        }

        // A comment line whose next line is another comment takes the line
        // break into its own trivia span, so a block of comment lines tiles
        // as one span per line. The last comment before code leaves the
        // break to the whitespace run that follows it.
        if self.peek() == Some(b'\n') && self.peek_at(1) == Some(b'/') {
            self.bump();
        }

        self.trivia.push(Trivia {
            kind: if doc { TriviaKind::DocComment } else { TriviaKind::LineComment },
            range: start..self.pos,
        });
    }

    /// `/* … */`, which can hold another one.
    fn lex_block_comment(&mut self, start: usize) {
        let opening = &self.source[start..];

        for (doc, line) in [("/**", "///"), ("/*!", "//!")] {
            if opening.starts_with(doc) && !opening.starts_with("/**/") && !opening.starts_with("/***") {
                self.errors.push(LexError {
                    range: start..start + doc.len(),
                    message: format!("`{doc} … */` isn't a doc comment: write `{line}` before each line"),
                    instead: None,
                });
            }
        }

        let mut depth = 0;

        loop {
            match (self.peek(), self.peek_at(1)) {
                (None, _) => {
                    self.errors.push(LexError {
                        range: start..start + 2,
                        message: "this comment never ends: add `*/`".to_string(),
                        instead: None,
                    });
                    break;
                }
                (Some(b'/'), Some(b'*')) => {
                    self.bump();
                    depth += 1;
                }
                (Some(b'*'), Some(b'/')) => {
                    self.bump();
                    depth -= 1;
                }
                _ => {}
            }

            self.bump();

            if depth == 0 {
                break;
            }
        }

        self.trivia.push(Trivia { kind: TriviaKind::BlockComment, range: start..self.pos });
    }

    /// `r"…"`: nothing in it has a meaning, and the next quote ends it.
    fn lex_raw_string(&mut self, start: usize) {
        let end = self.source[self.pos + 1..].find('"');
        self.skip_to(end.map_or(self.source.len(), |end| self.pos + 1 + end + 1));

        if end.is_none() {
            self.error(start, "this text never ends: write a `\"` where it ends");
        }

        self.push_token(TokenKind::Literal, start);
    }

    /// `r#"…"#` of Rust, which can have quotes in it.
    fn lex_text_of_rust(&mut self, start: usize) {
        let text = start + self.source[start..].find('"').unwrap() + 1;
        let close = format!("\"{}", &self.source[start + 1..text - 1]);
        let end = self.source[text..].find(&close).map(|end| text + end);
        self.skip_to(end.map_or(self.source.len(), |end| end + close.len()));
        self.error(start, "Nozomi has no `r#\"…\"#`: write `\\\"` for a quote inside a text");
        let inside = end.map(|end| &self.source[text..end]).filter(|inside| !inside.contains("#{"));
        let written = inside.map(|inside| format!("\"{}\"", inside.replace('\\', "\\\\").replace('"', "\\\"")));
        self.errors.last_mut().unwrap().instead = written;
        self.push_token(TokenKind::Literal, start);
    }

    /// Goes on to `end`, and counts the lines on the way.
    fn skip_to(&mut self, end: usize) {
        while self.pos < end {
            self.bump();
        }
    }

    /// `"""…"""` isn't Nozomi, but Python, Swift and Java have it.
    fn lex_triple_quotes(&mut self, start: usize) {
        self.pos += 3;
        self.error(start, "text has one `\"` on each side, also when it spans several lines");
        let end = self.source[self.pos..].find("\"\"\"");
        self.skip_to(end.map_or(self.source.len(), |end| self.pos + end + 3));
        self.push_token(TokenKind::Literal, start);
    }

    /// Lex a `"` or `b"` string. With the texts in its holes it is one token.
    fn lex_string(&mut self, start: usize) {
        self.bump(); // opening quote
        let end = text_end(self.source.as_bytes(), self.pos);

        while self.pos < end {
            self.bump();
        }

        if self.peek().is_some() {
            self.bump();
        } else {
            self.error(start, "this text never ends: write a `\"` where it ends");
        }

        self.push_token(TokenKind::Literal, start);
    }

    /// A `'` is a character literal when one character or an escape follows
    /// and a closing quote; otherwise it opens a lifetime.
    fn lex_quote(&mut self, start: usize) {
        self.bump(); // opening quote
        if self.peek() == Some(b'\\') {
            return self.lex_escaped_char(start);
        }

        if self.peek() == Some(b'\'') && self.peek_at(1) != Some(b'\'') {
            self.bump();
            self.error(start, "there is no character between the quotes: a space is `' '`, an empty text `\"\"`");
            return self.push_token(TokenKind::Literal, start);
        }

        // A whole character: `'é'` is one character, not two bytes.
        self.next_char();

        if self.peek() == Some(b'\'') {
            self.bump();
            self.push_token(TokenKind::Literal, start);
            return;
        }

        // If another `'` closes on the same line (and isn't starting a second lifetime like `&'a`),
        // it's a single-quoted string like `'hello'`.
        let after_lifetime_intro =
            matches!(self.tokens.last().map(|t| &t.kind), Some(TokenKind::Punct(Punct::Amp | Punct::Lt)));
        if !after_lifetime_intro {
            if let Some(rel) = self.source[self.pos..].find(['\'', '\n']) {
                let close = self.pos + rel;
                let starts_next_ident = self.bytes.get(close + 1).is_some_and(|&c| is_ident_start(c));
                if self.bytes[close] == b'\'' && !starts_next_ident {
                    self.skip_to(close + 1);
                    self.error(
                        start,
                        "strings use double quotes, not single quotes: write `\"...\"` (`'a'` is for a single `char`)",
                    );
                    self.offer_text(self.source[start + 1..close].into());
                    self.push_token(TokenKind::Literal, start);
                    return;
                }
            }
        }

        // Otherwise a lifetime: 'name, no closing quote.
        while let Some(c) = self.peek() {
            if is_ident_continue(c) {
                self.bump();
            } else {
                break;
            }
        }

        if self.pos == start + 1 {
            self.error(start, "expected a character or lifetime after `'`");
        }

        self.push_token(TokenKind::Lifetime, start);
    }

    /// Backtick template literals from JavaScript/TypeScript/Go.
    fn lex_backtick(&mut self, start: usize) {
        self.bump(); // opening `
        while let Some(c) = self.peek() {
            self.bump();
            if c == b'`' {
                break;
            }
        }
        self.error(start, "strings use double quotes and `#{...}`, not backticks: write `\"hello #{name}\"`");
        self.offer_text(self.source[start + 1..self.pos].trim_end_matches('`').replace("${", "#{"));
        self.push_token(TokenKind::Literal, start);
    }

    /// A `\` starts no lifetime, so this is a character up to the next quote.
    fn lex_escaped_char(&mut self, start: usize) {
        self.bump(); // the backslash
        self.next_char(); // it can be a quote: `'\''`
        while !matches!(self.peek(), None | Some(b'\'') | Some(b'\n')) {
            self.bump();
        }

        if self.peek() == Some(b'\'') {
            self.bump();
        } else {
            self.error(start, "this character has no closing `'`");
        }

        self.push_token(TokenKind::Literal, start);
    }

    fn lex_number(&mut self, start: usize) {
        let prefixed = self.peek() == Some(b'0') && matches!(self.peek_at(1), Some(b'x' | b'X' | b'o' | b'b'));

        if prefixed {
            self.bump();
            self.bump();
        }

        // The letters of `0xff` are digits, and those of `5f32` are its type.
        while let Some(c) = self.peek() {
            let is_digit = if prefixed { c.is_ascii_hexdigit() } else { c.is_ascii_digit() };

            if !is_digit && (c != b'_' || self.suffix_ahead()) {
                break;
            }

            self.bump();
        }

        // A float needs a digit after the dot; `1.foo()` is not a float.
        if !prefixed && self.peek() == Some(b'.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            self.bump();

            while let Some(c) = self.peek() {
                if c.is_ascii_digit() || (c == b'_' && !self.suffix_ahead()) {
                    self.bump();
                } else {
                    break;
                }
            }
        }

        if self.exponent_ahead() {
            self.bump(); // the `e`
            self.bump(); // the sign or the first digit
            while self.peek().is_some_and(|c| c.is_ascii_digit() || (c == b'_' && !self.suffix_ahead())) {
                self.bump();
            }
        }

        self.suffix();
        self.push_token(TokenKind::Literal, start);
    }

    /// Do `e5`, `E+5` or `e-5` come next?
    fn exponent_ahead(&self) -> bool {
        let digit_at = |offset| self.peek_at(offset).is_some_and(|c| c.is_ascii_digit());
        matches!(self.peek(), Some(b'e' | b'E'))
            && (digit_at(1) || matches!(self.peek_at(1), Some(b'+' | b'-')) && digit_at(2))
    }

    /// Is the next byte the `_` of `0_u32`, and not that of `1_000`?
    fn suffix_ahead(&self) -> bool {
        self.peek() == Some(b'_') && self.peek_at(1).is_some_and(|n| n.is_ascii_alphabetic())
    }

    /// The type of a number, `5u32`, is part of its token. The parser says whether there is
    /// such a type.
    fn suffix(&mut self) {
        while self.peek().is_some_and(is_ident_continue) {
            self.bump();
        }
    }

    fn lex_ident(&mut self, start: usize) {
        while let Some(c) = self.peek() {
            if is_ident_continue(c) {
                self.bump();
            } else {
                break;
            }
        }

        let kind = match Keyword::of(&self.source[start..self.pos]) {
            Some(keyword) if !self.is_member(start) => TokenKind::Keyword(keyword),
            _ => TokenKind::Ident,
        };

        self.push_token(kind, start);
    }

    /// `then` in `order.then other`, `order |> .then other` and `use Rust.rules.then.Rule`. There a
    /// word of the language is a name as any other. The `if` of `0..if` isn't one.
    fn is_member(&self, start: usize) -> bool {
        let is_dot = |t: &Token, end: usize| t.kind == TokenKind::Punct(Punct::Dot) && t.range.end == end;

        match self.tokens.as_slice() {
            [.., before, dot] => is_dot(dot, start) && !is_dot(before, dot.range.start),
            [dot] => is_dot(dot, start),
            [] => false,
        }
    }

    fn lex_punct(&mut self, start: usize) {
        // Inside a generic list `>` closes one level and never forms a
        // two-character token: `>>` splits into two `>` and `>=` into `>`
        // and `=`. `Vector<Vector<u32>>` therefore closes both levels.
        if self.peek() == Some(b'>') && self.angle_depth > 0 {
            self.bump();
            self.angle_depth -= 1;
            self.push_token(TokenKind::Punct(Punct::Gt), start);
            return;
        }

        if self.peek() == Some(b'<') && self.peek_at(1) == Some(b'<') && self.peek_at(2) == Some(b'%') {
            self.bump();
            self.bump();
            self.bump();
            self.push_token(TokenKind::Punct(Punct::ShiftLeftPercent), start);
            return;
        }

        // Two-character punctuation first.
        const TWO: &[(u8, u8, Punct)] = &[
            (b':', b':', Punct::ColonColon),
            (b'-', b'>', Punct::Arrow),
            (b'|', b'>', Punct::PipeArrow),
            (b'=', b'=', Punct::EqEq),
            (b'!', b'=', Punct::NotEq),
            (b'<', b'=', Punct::LtEq),
            (b'>', b'=', Punct::GtEq),
            (b'<', b'<', Punct::ShiftLeft),
            (b'>', b'>', Punct::ShiftRight),
            (b'&', b'&', Punct::DoubleAmp),
            (b'|', b'|', Punct::Pipe),
            (b'+', b'=', Punct::PlusAssign),
            (b'-', b'=', Punct::MinusAssign),
            (b'*', b'=', Punct::StarAssign),
            (b'/', b'=', Punct::SlashAssign),
            (b'%', b'=', Punct::PercentAssign),
            (b'*', b'%', Punct::StarPercent),
            (b'+', b'%', Punct::PlusPercent),
            (b'-', b'%', Punct::MinusPercent),
        ];

        if let Some(first) = self.peek() {
            if let Some((_, _, punct)) = TWO.iter().find(|(a, b, _)| *a == first && self.peek_at(1) == Some(*b)) {
                self.bump();
                self.bump();
                self.push_token(TokenKind::Punct(*punct), start);
                return;
            }
        }

        let single = match self.bump() {
            b'(' => Punct::LParen,
            b')' => Punct::RParen,
            b'[' => Punct::LBracket,
            b']' => Punct::RBracket,
            b'{' => Punct::LBrace,
            b'}' => Punct::RBrace,
            b',' => Punct::Comma,
            b'.' => Punct::Dot,
            b':' => Punct::Colon,
            b';' => Punct::Semicolon,
            b'=' => Punct::Assign,
            b'+' => Punct::Plus,
            b'-' => Punct::Minus,
            b'*' => Punct::Star,
            b'/' => Punct::Slash,
            b'%' => Punct::Percent,
            b'!' => Punct::Bang,
            b'&' => Punct::Amp,
            b'|' => Punct::Pipe,
            b'^' => Punct::Caret,
            b'~' => Punct::Tilde,
            b'?' => Punct::Question,
            b'#' => Punct::Hash,
            b'@' => Punct::At,
            b'<' => {
                if self.opens_generics(start) {
                    self.angle_depth += 1;
                }

                Punct::Lt
            }
            b'>' => Punct::Gt,
            other => {
                self.error(start, &format!("unexpected character `{}`", other as char));
                Punct::Comma // placeholder; the error is what matters
            }
        };

        self.track_brackets(single);
        self.push_token(TokenKind::Punct(single), start);
    }

    /// Does the `<` just consumed open a generic list? Only when it touches
    /// the name before it — `Vector<T>`, `let largest<T: Shape>` — the
    /// same touching rule as for calls. Everywhere else `<` compares.
    fn opens_generics(&self, start: usize) -> bool {
        self.tokens.last().is_some_and(|prev| prev.kind == TokenKind::Ident && prev.range.end == start)
    }

    fn track_brackets(&mut self, punct: Punct) {
        self.bracket_depth = match punct {
            Punct::LParen | Punct::LBracket | Punct::LBrace => self.bracket_depth + 1,
            Punct::RParen | Punct::RBracket | Punct::RBrace => self.bracket_depth.saturating_sub(1),
            _ => self.bracket_depth,
        };
    }

    fn push_token(&mut self, kind: TokenKind, start: usize) {
        let multiline = self.source[start..self.pos].contains('\n');
        self.tokens.push(Token {
            kind,
            range: start..self.pos,
            line: if multiline {
                // A multi-line token belongs to the line it starts on.
                self.line_of_offset(start)
            } else {
                self.line
            },
            multiline,
        });
    }

    fn line_of_offset(&self, offset: usize) -> u32 {
        self.lines.partition_point(|&start| start <= offset) as u32
    }

    fn error(&mut self, start: usize, message: &str) {
        let range = start..self.pos.max(start + 1);
        self.errors.push(LexError { range, message: message.to_string(), instead: None });
    }

    /// `text` between double quotes, for a text that has other ones in another language.
    fn offer_text(&mut self, text: String) {
        let is_plain = !text.contains(['"', '\n', '\\']);
        self.errors.last_mut().unwrap().instead = is_plain.then(|| format!("\"{text}\""));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tokens and trivia tile the source exactly.
    fn assert_lossless(lexed: &Lexed) {
        let mut spans: Vec<std::ops::Range<usize>> =
            lexed.tokens.iter().map(|t| t.range.clone()).chain(lexed.trivia.iter().map(|t| t.range.clone())).collect();
        spans.sort_by_key(|r| r.start);
        let mut next = 0;

        for range in spans {
            assert_eq!(range.start, next, "gap or overlap before {range:?}");
            next = range.end;
        }

        assert_eq!(next, lexed.source.len(), "source not fully covered");
    }

    fn kinds(source: &str) -> Vec<TokenKind> {
        let lexed = lex(source);
        assert_lossless(&lexed);
        assert!(lexed.errors.is_empty(), "{:?}", lexed.errors);
        lexed.tokens.iter().map(|t| t.kind).collect()
    }

    #[test]
    fn tokens_and_keywords() {
        assert_eq!(
            kinds("let x = 1"),
            vec![
                TokenKind::Keyword(Keyword::Let),
                TokenKind::Ident,
                TokenKind::Punct(Punct::Assign),
                TokenKind::Literal,
            ]
        );
    }

    #[test]
    fn a_word_after_a_dot_is_a_name() {
        let words = |source: &str| {
            let lexed = lex(source);
            let words = lexed.tokens.iter().filter(|t| matches!(t.kind, TokenKind::Keyword(_)));
            words.map(|t| t.text(&lexed.source).to_string()).collect::<Vec<_>>()
        };

        assert_eq!(words("a.then b |> .match c |> f .type.if\n  .with\nuse Rust.a.move.b"), ["use"]);
        // The end of a range, and a dot that has no name yet.
        assert_eq!(words("0..if a then 1 else 2"), ["if", "then", "else"]);
        assert_eq!(words("a. then"), ["then"]);
        assert_eq!(words("a.\nthen"), ["then"]);
    }

    #[test]
    fn spacing_and_touching() {
        let lexed = lex("f x.len()");
        assert_lossless(&lexed);
        // A space is a gap, so `f` and `x` do not touch: after a space an
        // argument is a new one. Only `(` and `[` need the touching
        // rule, and a space there starts a new argument too.
        let touching = lexed.tokens[1].touches(&lexed.tokens[0]);
        assert!(!touching, "a space separates `f` from `x`");
        assert!(lexed.tokens[2].touches(&lexed.tokens[1]), "`.len` touches `x`");
    }

    #[test]
    fn string_inside_a_hole_stays_in_one_token() {
        let lexed = lex("print \"#{m.get \"k\":?}!\"");
        assert_eq!(lexed.tokens.len(), 2, "{:?}", lexed.tokens);
        assert!(lexed.errors.is_empty());
    }

    #[test]
    fn a_text_in_a_hole_can_have_quotes_and_braces() {
        for hole in [
            r#"s.replace "\"" "\"\"""#,
            r#"f "}""#,
            r#"f "{" + g r"C:\""#,
            r#"s.split '"'"#,
            r#"s.split '}'"#,
            r#"f "a #{g "}"} b""#,
        ] {
            let source = format!("\"#{{{hole}}}!\"");
            let lexed = lex(&source);
            assert_eq!(lexed.tokens.len(), 1, "{source}");
            assert!(lexed.errors.is_empty(), "{source}");
            assert_eq!(hole_end(source.as_bytes(), 3), 3 + hole.len(), "{source}");
        }
    }

    #[test]
    fn literals() {
        // The source has six literals: the count used to be 7, but each
        // character literal is one token.
        assert_eq!(kinds("1 1.5 0x_ff 1e6 'a' '\\n'"), vec![TokenKind::Literal; 6]);
        assert_eq!(kinds("1e-5 1E+5 0o17 '\\u{41}' '\\''"), vec![TokenKind::Literal; 5]);
        assert_eq!(kinds("'a"), vec![TokenKind::Lifetime]);
        // The type of a number is part of its token.
        assert_eq!(kinds("0u32 0_u32 0.5f64 1e5f32 0xffu8 0b1i8 5f32 5xyz"), vec![TokenKind::Literal; 8]);
        // A `_`-then-digit stays a digit separator inside one literal.
        assert_eq!(kinds("1_000"), vec![TokenKind::Literal]);
        assert_eq!(kinds("\"hi #{name}\""), vec![TokenKind::Literal]);
        assert_eq!(kinds("b\"PNG\""), vec![TokenKind::Literal]);
    }

    #[test]
    fn multiline_string_is_one_token() {
        let lexed = lex("\"a\n  b\" tail");
        assert_lossless(&lexed);
        assert!(lexed.tokens[0].multiline);
        assert_eq!(lexed.tokens.len(), 2);
    }

    #[test]
    fn lines_are_counted_in_every_text() {
        for text in ["\"a\nb\"", "r\"a\nb\"", "\"#{f\n x}\"", "\"\"\"a\nb\"\"\""] {
            let lexed = lex(&format!("{text} x\ny"));
            let lines: Vec<u32> = lexed.tokens.iter().map(|t| t.line).collect();
            assert_eq!(lines, [1, 2, 3], "{text}");
        }
    }

    #[test]
    fn a_raw_string_ends_at_the_next_quote() {
        assert_eq!(kinds(r##"r"C:\" r"#{""##), vec![TokenKind::Literal, TokenKind::Literal]);
    }

    #[test]
    fn three_quotes_are_one_error() {
        let lexed = lex("let a = \"\"\"\n  b \"c\"\n\"\"\"\nlet d = \"\"");
        assert_lossless(&lexed);
        assert_eq!(lexed.errors.len(), 1);
        assert_eq!(lexed.tokens.len(), 8);
    }

    #[test]
    fn multi_character_punctuation() {
        assert_eq!(
            kinds(":: -> |> == != <= >= << >> && || += -= *= /= %= *% +% -% <<%"),
            vec![
                TokenKind::Punct(Punct::ColonColon),
                TokenKind::Punct(Punct::Arrow),
                TokenKind::Punct(Punct::PipeArrow),
                TokenKind::Punct(Punct::EqEq),
                TokenKind::Punct(Punct::NotEq),
                TokenKind::Punct(Punct::LtEq),
                TokenKind::Punct(Punct::GtEq),
                TokenKind::Punct(Punct::ShiftLeft),
                TokenKind::Punct(Punct::ShiftRight),
                TokenKind::Punct(Punct::DoubleAmp),
                TokenKind::Punct(Punct::Pipe),
                TokenKind::Punct(Punct::PlusAssign),
                TokenKind::Punct(Punct::MinusAssign),
                TokenKind::Punct(Punct::StarAssign),
                TokenKind::Punct(Punct::SlashAssign),
                TokenKind::Punct(Punct::PercentAssign),
                TokenKind::Punct(Punct::StarPercent),
                TokenKind::Punct(Punct::PlusPercent),
                TokenKind::Punct(Punct::MinusPercent),
                TokenKind::Punct(Punct::ShiftLeftPercent),
            ]
        );
    }

    #[test]
    fn comments_are_trivia() {
        let lexed = lex("// a doc\n/// doc\nx");
        assert_lossless(&lexed);
        assert_eq!(lexed.trivia.len(), 3);
        assert_eq!(lexed.trivia[1].kind, TriviaKind::DocComment);
        assert_eq!(lexed.tokens.len(), 1);
    }

    #[test]
    fn a_script_starts_with_a_line_for_the_system() {
        let lexed = lex("#!/usr/bin/env -S nozomi run\n/// doc\nx");
        assert_lossless(&lexed);
        assert!(lexed.errors.is_empty());
        assert_eq!(lexed.trivia[0].kind, TriviaKind::LineComment);
        assert_eq!(lexed.trivia[1].kind, TriviaKind::DocComment);
        assert_eq!((lexed.tokens.len(), lexed.tokens[0].line), (1, 3));

        for elsewhere in ["\n#!/bin/sh", " #!/bin/sh", "x\n#!/bin/sh"] {
            assert!(lex(elsewhere).tokens.len() > 2, "{elsewhere:?}");
        }
    }

    #[test]
    fn block_comments_are_trivia_and_nest() {
        let lexed = lex("/* a /* b */\n c */ x /**/ y");
        assert_lossless(&lexed);
        assert!(lexed.errors.is_empty());
        assert_eq!(lexed.trivia[0].kind, TriviaKind::BlockComment);
        assert_eq!(lexed.tokens.len(), 2);
        assert_eq!(lexed.tokens[0].line, 2);
    }

    #[test]
    fn block_comment_errors() {
        for (source, message) in [
            ("x /* a", "this comment never ends: add `*/`"),
            ("/** a */", "`/** … */` isn't a doc comment: write `///` before each line"),
            ("/*! a */", "`/*! … */` isn't a doc comment: write `//!` before each line"),
        ] {
            let lexed = lex(source);
            assert_lossless(&lexed);
            assert_eq!(lexed.errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>(), [message]);
        }
    }

    #[test]
    fn unterminated_string_is_an_error() {
        let lexed = lex("\"oops");
        assert_eq!(lexed.errors.len(), 1);
        assert_lossless(&lexed);
    }

    #[test]
    fn unexpected_character_is_an_error() {
        let lexed = lex("x $ y");
        assert_eq!(lexed.errors.len(), 1);
    }

    #[test]
    fn unicode_idents() {
        assert_eq!(kinds("café naïve"), vec![TokenKind::Ident; 2]);
    }

    #[test]
    fn line_indent() {
        let lexed = lex("a\n  b");
        let a = &lexed.tokens[0];
        let b = &lexed.tokens[1];
        assert_eq!(lexed.line_indent(&a), 0);
        assert_eq!(lexed.line_indent(&b), 2);
    }
}
