//! SQL dumps: read one statement at a time, replace a site's address inside
//! string values without breaking PHP-serialized data, and (for a dump from
//! elsewhere) drop what a site's own database user may not or should not run.
//!
//! A value that holds the old address is unescaped, rewritten and escaped
//! again; every other byte passes through unchanged. Serialized PHP values
//! (`a:2:{...}`, `s:5:"hello";`, objects, nested ones inside strings) are
//! parsed and written back with their byte lengths recomputed; a value that
//! only looks serialized is replaced as plain text.

use serde::Serialize;
use std::io::{self, BufRead, Write};

// ---------------------------------------------------------------------------
// addresses

/// One replacement: `from` → `to`, both as bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub from: Vec<u8>,
    pub to: Vec<u8>,
    /// An address: a match followed by more of a host name is another
    /// address and stays. A table prefix matches anywhere.
    pub bounded: bool,
}

impl Pair {
    /// A table prefix: `SERVMASK_PREFIX_` → `wp_`.
    pub fn prefix(from: &str, to: &str) -> Self {
        Self {
            from: from.as_bytes().to_vec(),
            to: to.as_bytes().to_vec(),
            bounded: false,
        }
    }
}

/// The replacements that move a site from `old` to `new` (both full
/// addresses like `https://example.com/blog`; a trailing `/` is ignored):
/// the old address under either scheme, also as JSON writes it (`\/`).
pub fn url_pairs(old: &str, new: &str) -> Vec<Pair> {
    let old = old.trim().trim_end_matches('/');
    let new = new.trim().trim_end_matches('/');
    let rest = old
        .strip_prefix("https://")
        .or_else(|| old.strip_prefix("http://"))
        .unwrap_or(old);
    if rest.is_empty() || new.is_empty() {
        return Vec::new();
    }
    let mut pairs = Vec::new();
    for scheme in ["https://", "http://"] {
        let from = format!("{scheme}{rest}");
        if from != new {
            pairs.push(Pair {
                from: json_slashes(&from).into_bytes(),
                to: json_slashes(new).into_bytes(),
                bounded: true,
            });
            pairs.push(Pair {
                from: from.into_bytes(),
                to: new.as_bytes().to_vec(),
                bounded: true,
            });
        }
    }
    pairs
}

fn json_slashes(s: &str) -> String {
    s.replace('/', "\\/")
}

/// Bytes that continue a host name or address after a match: then it was
/// another address (`old.com.au`, `old.com:8080`, `old.com-shop`).
fn continues(rest: &[u8]) -> bool {
    match rest {
        [b, ..] if b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_' => true,
        [b'.', b, ..] if b.is_ascii_alphanumeric() => true,
        [b':', b, ..] if b.is_ascii_digit() => true,
        _ => false,
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Whether any pair could match in `data`: a quick test on the first bytes
/// they start with ("http", a prefix), each looked for once.
fn may_match(data: &[u8], pairs: &[Pair]) -> bool {
    let mut seen: Vec<&[u8]> = Vec::new();
    pairs.iter().any(|p| {
        let key = &p.from[..p.from.len().min(4)];
        if seen.contains(&key) {
            return false;
        }
        seen.push(key);
        find(data, key).is_some()
    })
}

/// Plain replacement; `None` if nothing matched.
fn replace_plain(data: &[u8], pairs: &[Pair]) -> Option<Vec<u8>> {
    let mut out: Option<Vec<u8>> = None;
    let (mut i, mut copied) = (0, 0);
    while i < data.len() {
        let b = data[i];
        let hit = pairs.iter().find(|p| {
            p.from.first() == Some(&b)
                && data[i..].starts_with(&p.from)
                && !(p.bounded && continues(&data[i + p.from.len()..]))
        });
        match hit {
            Some(p) => {
                let o = out.get_or_insert_with(|| Vec::with_capacity(data.len() + 16));
                o.extend_from_slice(&data[copied..i]);
                o.extend_from_slice(&p.to);
                i += p.from.len();
                copied = i;
            }
            None => i += 1,
        }
    }
    out.map(|mut o| {
        o.extend_from_slice(&data[copied..]);
        o
    })
}

/// Replace in one value: as serialized PHP data if it is that, else as
/// text. `None` if nothing changed.
pub fn replace_value(data: &[u8], pairs: &[Pair]) -> Option<Vec<u8>> {
    replace_at_depth(data, pairs, 0)
}

const MAX_DEPTH: usize = 64;

fn replace_at_depth(data: &[u8], pairs: &[Pair], depth: usize) -> Option<Vec<u8>> {
    if !may_match(data, pairs) {
        return None;
    }
    if depth < MAX_DEPTH && matches!(data, [b'a' | b'O' | b's' | b'C', b':', ..]) {
        let mut p = Serialized {
            s: data,
            i: 0,
            out: Vec::with_capacity(data.len() + 16),
            pairs,
            depth,
            changed: false,
        };
        if p.value(0).is_some() && p.i == data.len() {
            return p.changed.then_some(p.out);
        }
    }
    replace_plain(data, pairs)
}

/// A parser that copies serialized PHP data, replacing inside strings.
struct Serialized<'a> {
    s: &'a [u8],
    i: usize,
    out: Vec<u8>,
    pairs: &'a [Pair],
    depth: usize,
    changed: bool,
}

impl Serialized<'_> {
    fn byte(&mut self, b: u8) -> Option<()> {
        (self.s.get(self.i) == Some(&b)).then(|| {
            self.i += 1;
        })
    }

    /// Digits (with an optional sign) up to `end`, consumed with it.
    fn number(&mut self, end: u8) -> Option<usize> {
        let start = self.i;
        let len = self.s[start..].iter().position(|&b| b == end)?;
        let text = std::str::from_utf8(&self.s[start..start + len]).ok()?;
        let n: usize = text.parse().ok()?;
        self.i = start + len + 1;
        Some(n)
    }

    /// `<len>:"<bytes>"` → where the bytes are.
    fn counted(&mut self, open: u8, close: u8) -> Option<std::ops::Range<usize>> {
        let len = self.number(b':')?;
        self.byte(open)?;
        let start = self.i;
        let end = start.checked_add(len)?;
        if end >= self.s.len() || self.s[end] != close {
            return None;
        }
        self.i = end + 1;
        Some(start..end)
    }

    fn value(&mut self, nesting: usize) -> Option<()> {
        if nesting > MAX_DEPTH {
            return None;
        }
        let tag = *self.s.get(self.i)?;
        let start = self.i;
        match tag {
            b'N' => {
                self.i += 1;
                self.byte(b';')?;
                self.out.extend_from_slice(b"N;");
            }
            b'b' | b'i' | b'd' | b'r' | b'R' => {
                self.i += 1;
                self.byte(b':')?;
                let len = self.s[self.i..].iter().take(64).position(|&b| b == b';')?;
                let ok = self.s[self.i..self.i + len]
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || b"-+.".contains(b));
                if !ok || len == 0 {
                    return None;
                }
                self.i += len + 1;
                self.out.extend_from_slice(&self.s[start..self.i]);
            }
            b's' => {
                self.i += 1;
                self.byte(b':')?;
                let range = self.counted(b'"', b'"')?;
                self.byte(b';')?;
                let s = self.s;
                let new = replace_at_depth(&s[range.clone()], self.pairs, self.depth + 1);
                if new.is_some() {
                    self.changed = true;
                }
                let payload = new.as_deref().unwrap_or(&s[range]);
                self.out
                    .extend_from_slice(format!("s:{}:\"", payload.len()).as_bytes());
                self.out.extend_from_slice(payload);
                self.out.extend_from_slice(b"\";");
            }
            b'E' => {
                self.i += 1;
                self.byte(b':')?;
                self.counted(b'"', b'"')?;
                self.byte(b';')?;
                self.out.extend_from_slice(&self.s[start..self.i]);
            }
            b'a' => {
                self.i += 1;
                self.byte(b':')?;
                let n = self.number(b':')?;
                self.byte(b'{')?;
                self.out.extend_from_slice(&self.s[start..self.i]);
                self.members(n, nesting)?;
            }
            b'O' => {
                self.i += 1;
                self.byte(b':')?;
                self.counted(b'"', b'"')?;
                self.byte(b':')?;
                let n = self.number(b':')?;
                self.byte(b'{')?;
                self.out.extend_from_slice(&self.s[start..self.i]);
                self.members(n, nesting)?;
            }
            b'C' => {
                self.i += 1;
                self.byte(b':')?;
                self.counted(b'"', b'"')?;
                self.byte(b':')?;
                let head_end = self.i;
                let range = self.counted(b'{', b'}')?;
                let payload = self.s[range].to_vec();
                let new = replace_at_depth(&payload, self.pairs, self.depth + 1);
                if new.is_some() {
                    self.changed = true;
                }
                let payload = new.unwrap_or(payload);
                self.out.extend_from_slice(&self.s[start..head_end]);
                self.out
                    .extend_from_slice(format!("{}:{{", payload.len()).as_bytes());
                self.out.extend_from_slice(&payload);
                self.out.push(b'}');
            }
            _ => return None,
        }
        Some(())
    }

    /// `n` key/value pairs and the closing `}`.
    fn members(&mut self, n: usize, nesting: usize) -> Option<()> {
        for _ in 0..n.checked_mul(2)? {
            self.value(nesting + 1)?;
        }
        self.byte(b'}')?;
        self.out.push(b'}');
        Some(())
    }
}

// ---------------------------------------------------------------------------
// SQL string literals

/// The value of a quoted SQL string's inside (`''` and backslash escapes).
fn unescape(inner: &[u8], quote: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(inner.len());
    let mut i = 0;
    while i < inner.len() {
        let b = inner[i];
        if b == b'\\' && i + 1 < inner.len() {
            let c = inner[i + 1];
            match c {
                b'0' => out.push(0),
                b'b' => out.push(8),
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'Z' => out.push(26),
                // Kept with their backslash (LIKE patterns), as MySQL does.
                b'%' | b'_' => out.extend_from_slice(&[b'\\', c]),
                _ => out.push(c),
            }
            i += 2;
        } else if b == quote && inner.get(i + 1) == Some(&quote) {
            out.push(quote);
            i += 2;
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

/// A quoted SQL string for `value`, escaped as mysqldump does.
fn escape(value: &[u8], quote: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len() + 8);
    out.push(quote);
    for &b in value {
        match b {
            0 => out.extend_from_slice(b"\\0"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            26 => out.extend_from_slice(b"\\Z"),
            b'\\' | b'\'' | b'"' => out.extend_from_slice(&[b'\\', b]),
            _ => out.push(b),
        }
    }
    out.push(quote);
    out
}

// ---------------------------------------------------------------------------
// statements

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Space,
    Word,
    Punct,
    /// A quoted string; `closed` is false if the input ended inside it.
    Str {
        closed: bool,
    },
    Ident,
    Comment,
    /// `/*!40101` (MySQL runs what follows) and its `*/`.
    VersionOpen,
    VersionClose,
    /// The statement's delimiter.
    End,
}

#[derive(Debug, Clone, Copy)]
struct Tok {
    kind: Kind,
    start: usize,
    end: usize,
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80
}

/// Splits a dump into statements (honoring `DELIMITER`), as tokens.
struct Scanner<R> {
    input: R,
    buf: Vec<u8>,
    pos: usize,
    eof: bool,
    delimiter: Vec<u8>,
}

impl<R: BufRead> Scanner<R> {
    fn new(input: R) -> Self {
        Self {
            input,
            buf: Vec::new(),
            pos: 0,
            eof: false,
            delimiter: b";".to_vec(),
        }
    }

    /// Make at least `n` bytes available, unless the input ends first.
    fn fill(&mut self, n: usize) -> io::Result<()> {
        while self.buf.len() - self.pos < n && !self.eof {
            if self.pos > 0 {
                self.buf.drain(..self.pos);
                self.pos = 0;
            }
            let chunk = self.input.fill_buf()?;
            if chunk.is_empty() {
                self.eof = true;
            } else {
                let len = chunk.len();
                self.buf.extend_from_slice(chunk);
                self.input.consume(len);
            }
        }
        Ok(())
    }

    fn peek(&mut self, ahead: usize) -> io::Result<Option<u8>> {
        self.fill(ahead + 1)?;
        Ok(self.buf.get(self.pos + ahead).copied())
    }

    fn take(&mut self, out: &mut Vec<u8>) {
        out.push(self.buf[self.pos]);
        self.pos += 1;
    }

    fn at_delimiter(&mut self) -> io::Result<bool> {
        let n = self.delimiter.len();
        self.fill(n)?;
        Ok(self.buf[self.pos..].starts_with(&self.delimiter))
    }

    /// The next statement into `stmt`/`toks`; false at the end.
    fn next(&mut self, stmt: &mut Vec<u8>, toks: &mut Vec<Tok>) -> io::Result<bool> {
        stmt.clear();
        toks.clear();
        let mut in_version = false;
        let mut code_tokens = 0usize;
        loop {
            let Some(b) = self.peek(0)? else {
                return Ok(!stmt.is_empty());
            };
            let start = stmt.len();
            if self.at_delimiter()? {
                for _ in 0..self.delimiter.len() {
                    self.take(stmt);
                }
                toks.push(Tok {
                    kind: Kind::End,
                    start,
                    end: stmt.len(),
                });
                return Ok(true);
            }
            let kind = match b {
                b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c => {
                    while matches!(
                        self.peek(0)?,
                        Some(b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c)
                    ) {
                        self.take(stmt);
                    }
                    Kind::Space
                }
                b'\'' | b'"' => {
                    self.take(stmt);
                    let mut closed = false;
                    while let Some(c) = self.peek(0)? {
                        self.take(stmt);
                        if c == b'\\' {
                            if self.peek(0)?.is_some() {
                                self.take(stmt);
                            }
                        } else if c == b {
                            if self.peek(0)? == Some(b) {
                                self.take(stmt);
                            } else {
                                closed = true;
                                break;
                            }
                        }
                    }
                    Kind::Str { closed }
                }
                b'`' => {
                    self.take(stmt);
                    while let Some(c) = self.peek(0)? {
                        self.take(stmt);
                        if c == b'`' {
                            if self.peek(0)? == Some(b'`') {
                                self.take(stmt);
                            } else {
                                break;
                            }
                        }
                    }
                    Kind::Ident
                }
                b'#' => self.line_comment(stmt)?,
                b'-' if self.peek(1)? == Some(b'-')
                    && self
                        .peek(2)?
                        .is_none_or(|c| c.is_ascii_whitespace() || c < 0x20) =>
                {
                    self.line_comment(stmt)?
                }
                b'/' if self.peek(1)? == Some(b'*') => {
                    if self.peek(2)? == Some(b'!') {
                        for _ in 0..3 {
                            self.take(stmt);
                        }
                        while self.peek(0)?.is_some_and(|c| c.is_ascii_digit()) {
                            self.take(stmt);
                        }
                        in_version = true;
                        Kind::VersionOpen
                    } else {
                        self.take(stmt);
                        self.take(stmt);
                        loop {
                            match self.peek(0)? {
                                None => break,
                                Some(b'*') if self.peek(1)? == Some(b'/') => {
                                    self.take(stmt);
                                    self.take(stmt);
                                    break;
                                }
                                Some(_) => self.take(stmt),
                            }
                        }
                        Kind::Comment
                    }
                }
                b'*' if in_version && self.peek(1)? == Some(b'/') => {
                    self.take(stmt);
                    self.take(stmt);
                    in_version = false;
                    Kind::VersionClose
                }
                b if is_word(b) => {
                    while self.peek(0)?.is_some_and(is_word) {
                        self.take(stmt);
                    }
                    Kind::Word
                }
                _ => {
                    self.take(stmt);
                    Kind::Punct
                }
            };
            toks.push(Tok {
                kind,
                start,
                end: stmt.len(),
            });
            if !matches!(kind, Kind::Space | Kind::Comment) {
                code_tokens += 1;
            }
            // The mysql client's DELIMITER command: the rest of its line.
            if code_tokens == 1
                && kind == Kind::Word
                && stmt[start..].eq_ignore_ascii_case(b"DELIMITER")
                && self.peek(0)?.is_some_and(|c| c == b' ' || c == b'\t')
            {
                let from = stmt.len();
                while let Some(c) = self.peek(0)? {
                    self.take(stmt);
                    if c == b'\n' {
                        break;
                    }
                }
                let new = String::from_utf8_lossy(&stmt[from..]).trim().to_owned();
                toks.push(Tok {
                    kind: Kind::Comment,
                    start: from,
                    end: stmt.len(),
                });
                if !new.is_empty() {
                    self.delimiter = new.into_bytes();
                }
                return Ok(true);
            }
        }
    }

    fn line_comment(&mut self, stmt: &mut Vec<u8>) -> io::Result<Kind> {
        while let Some(c) = self.peek(0)? {
            self.take(stmt);
            if c == b'\n' {
                break;
            }
        }
        Ok(Kind::Comment)
    }
}

/// The start of a statement's code, upper case, single spaces, for
/// recognizing it: `CREATE DATABASE IF NOT EXISTS`.
fn head(stmt: &[u8], toks: &[Tok]) -> String {
    let mut h = String::new();
    for t in toks {
        if h.len() >= 64 {
            break;
        }
        match t.kind {
            Kind::Space | Kind::Comment if h.is_empty() => {}
            Kind::Space | Kind::Comment => {
                if !h.ends_with(' ') {
                    h.push(' ');
                }
            }
            Kind::VersionOpen | Kind::VersionClose => {}
            Kind::Word | Kind::Punct => {
                h.push_str(&String::from_utf8_lossy(&stmt[t.start..t.end]).to_ascii_uppercase());
            }
            Kind::Ident => h.push('`'),
            Kind::Str { .. } => h.push('\''),
            Kind::End => break,
        }
    }
    h
}

/// Statements a dump from elsewhere may carry that must not run in a
/// site's database: other databases, server-wide settings and replication.
const DROPPED: [&str; 9] = [
    "CREATE DATABASE",
    "CREATE SCHEMA",
    "DROP DATABASE",
    "DROP SCHEMA",
    "USE ",
    "USE`",
    "SET @@GLOBAL.",
    "SET @@SESSION.SQL_LOG_BIN",
    "SET SQL_LOG_BIN",
];

fn word_is(stmt: &[u8], t: &Tok, w: &str) -> bool {
    t.kind == Kind::Word && stmt[t.start..t.end].eq_ignore_ascii_case(w.as_bytes())
}

fn punct_is(stmt: &[u8], t: Option<&Tok>, b: u8) -> bool {
    t.is_some_and(|t| t.kind == Kind::Punct && stmt[t.start] == b)
}

/// `DEFINER = user@host` (or `CURRENT_USER[()]`) starting at token `i`:
/// the index after it.
fn definer_end(stmt: &[u8], toks: &[Tok], i: usize) -> Option<usize> {
    let skip = |mut j: usize| {
        while toks.get(j).is_some_and(|t| t.kind == Kind::Space) {
            j += 1;
        }
        j
    };
    let mut j = skip(i + 1);
    if !punct_is(stmt, toks.get(j), b'=') {
        return None;
    }
    j = skip(j + 1);
    let account = |t: Option<&Tok>| {
        t.is_some_and(|t| {
            matches!(
                t.kind,
                Kind::Word | Kind::Ident | Kind::Str { closed: true }
            )
        })
    };
    let t = toks.get(j)?;
    if word_is(stmt, t, "CURRENT_USER") {
        j += 1;
        if punct_is(stmt, toks.get(j), b'(') && punct_is(stmt, toks.get(j + 1), b')') {
            j += 2;
        }
        return Some(j);
    }
    if !account(Some(t)) || !punct_is(stmt, toks.get(j + 1), b'@') || !account(toks.get(j + 2)) {
        return None;
    }
    Some(j + 3)
}

/// What a rewrite did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Stats {
    /// String values whose address (or table prefix) was replaced.
    pub values_changed: u64,
    /// Statements left out (other databases, server settings).
    pub statements_skipped: u64,
    /// `DEFINER=` clauses removed.
    pub definers_removed: u64,
}

/// Sent before a dump from elsewhere: the mode mysqldump's own header sets
/// (zero dates allowed, as WordPress's tables need them).
pub const SESSION_SQL_MODE: &[u8] = b"SET SESSION sql_mode = 'NO_AUTO_VALUE_ON_ZERO';\n";

/// How to rewrite a dump.
#[derive(Debug, Clone, Default)]
pub struct Rewrite {
    pub pairs: Vec<Pair>,
    /// For a dump from elsewhere, run as the site's own user: leave out
    /// [`DROPPED`] statements and `DEFINER=` clauses.
    pub sanitize: bool,
    /// A table prefix to replace: in table names, and in values (option
    /// and meta names like `SERVMASK_PREFIX_user_roles`).
    pub prefix: Option<Pair>,
}

/// `raw` with every `p.from` replaced; `None` if there was none.
fn replace_all(raw: &[u8], p: &Pair) -> Option<Vec<u8>> {
    find(raw, &p.from)?;
    let mut out = Vec::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = find(rest, &p.from) {
        out.extend_from_slice(&rest[..at]);
        out.extend_from_slice(&p.to);
        rest = &rest[at + p.from.len()..];
    }
    out.extend_from_slice(rest);
    Some(out)
}

impl Rewrite {
    /// Copy `input` to `output`, rewritten.
    pub fn run(&self, input: impl BufRead, output: &mut impl Write) -> io::Result<Stats> {
        let pairs: Vec<Pair> = self.pairs.iter().chain(&self.prefix).cloned().collect();
        let mut stats = Stats::default();
        let mut scanner = Scanner::new(input);
        let (mut stmt, mut toks) = (Vec::new(), Vec::new());
        while scanner.next(&mut stmt, &mut toks)? {
            if self.sanitize {
                let h = head(&stmt, &toks);
                if DROPPED.iter().any(|d| h.starts_with(d)) {
                    stats.statements_skipped += 1;
                    continue;
                }
            }
            let mut i = 0;
            while i < toks.len() {
                let t = toks[i];
                if self.sanitize
                    && word_is(&stmt, &t, "DEFINER")
                    && let Some(j) = definer_end(&stmt, &toks, i)
                {
                    stats.definers_removed += 1;
                    i = j;
                    continue;
                }
                let raw = &stmt[t.start..t.end];
                if t.kind == (Kind::Str { closed: true })
                    && raw.len() >= 2
                    && let Some(new) = rewrite_string(raw, &pairs)
                {
                    stats.values_changed += 1;
                    output.write_all(&new)?;
                } else if matches!(t.kind, Kind::Ident | Kind::Word)
                    && let Some(p) = &self.prefix
                    && let Some(new) = replace_all(raw, p)
                {
                    output.write_all(&new)?;
                } else {
                    output.write_all(raw)?;
                }
                i += 1;
            }
        }
        output.flush()?;
        Ok(stats)
    }
}

/// A quoted string with its value rewritten; `None` if nothing changed.
fn rewrite_string(raw: &[u8], pairs: &[Pair]) -> Option<Vec<u8>> {
    let quote = raw[0];
    let inner = &raw[1..raw.len() - 1];
    if !may_match(inner, pairs) {
        return None;
    }
    let value = unescape(inner, quote);
    replace_value(&value, pairs).map(|v| escape(&v, quote))
}

/// What a WordPress dump says about itself, found without importing it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// Tables it creates.
    pub tables: Vec<String>,
    /// `home` and `siteurl` from `<prefix>options`.
    pub home: Option<String>,
    pub siteurl: Option<String>,
    /// The table those came from.
    pub options_table: Option<String>,
}

impl Facts {
    /// The table prefix: `<prefix>options`, if a `<prefix>posts` is there too.
    pub fn table_prefix(&self) -> Option<String> {
        let table = self.options_table.as_deref()?;
        let prefix = table.strip_suffix("options")?;
        self.tables
            .iter()
            .any(|t| *t == format!("{prefix}posts"))
            .then(|| prefix.to_owned())
    }
}

fn ident_name(raw: &[u8]) -> String {
    let inner = raw
        .strip_prefix(b"`")
        .and_then(|r| r.strip_suffix(b"`"))
        .unwrap_or(raw);
    String::from_utf8_lossy(inner).replace("``", "`")
}

/// Read a dump's tables and WordPress address. With `prefix`, only
/// `<prefix>options` counts; else the first `…options` table with a `home`.
pub fn scan(input: impl BufRead, prefix: Option<&str>) -> io::Result<Facts> {
    let mut facts = Facts::default();
    let mut scanner = Scanner::new(input);
    let (mut stmt, mut toks) = (Vec::new(), Vec::new());
    while scanner.next(&mut stmt, &mut toks)? {
        let code: Vec<&Tok> = toks
            .iter()
            .filter(|t| !matches!(t.kind, Kind::Space | Kind::Comment))
            .collect();
        // CREATE TABLE [IF NOT EXISTS] `name`
        if code.len() > 2 && word_is(&stmt, code[0], "CREATE") && word_is(&stmt, code[1], "TABLE") {
            if let Some(t) = code[2..].iter().find(|t| {
                t.kind != Kind::Word || {
                    let w = &stmt[t.start..t.end];
                    !(w.eq_ignore_ascii_case(b"IF")
                        || w.eq_ignore_ascii_case(b"NOT")
                        || w.eq_ignore_ascii_case(b"EXISTS"))
                }
            }) && matches!(t.kind, Kind::Ident | Kind::Word)
            {
                facts.tables.push(ident_name(&stmt[t.start..t.end]));
            }
            continue;
        }
        // INSERT [IGNORE] INTO `xxoptions` ... VALUES (…,'home','value',…)
        if code.is_empty()
            || !(word_is(&stmt, code[0], "INSERT") || word_is(&stmt, code[0], "REPLACE"))
        {
            continue;
        }
        let Some(into) = code.iter().position(|t| word_is(&stmt, t, "INTO")) else {
            continue;
        };
        let Some(table) = code.get(into + 1) else {
            continue;
        };
        let table = ident_name(&stmt[table.start..table.end]);
        let wanted = match (prefix, &facts.options_table) {
            (Some(p), _) => table == format!("{p}options"),
            (None, Some(t)) => table == *t,
            (None, None) => table.ends_with("options"),
        };
        if !wanted {
            continue;
        }
        // Rows of (option_id, 'option_name', 'option_value', …); the id
        // may be quoted too (All-in-One WP Migration quotes every value).
        let text = |t: &Tok| unescape(&stmt[t.start + 1..t.end - 1], stmt[t.start]);
        let is_str = |t: &Tok| t.kind == (Kind::Str { closed: true });
        let is_id = |t: &Tok| {
            let digits = |b: &[u8]| !b.is_empty() && b.iter().all(u8::is_ascii_digit);
            (t.kind == Kind::Word && digits(&stmt[t.start..t.end]))
                || (is_str(t) && digits(&stmt[t.start + 1..t.end - 1]))
        };
        for w in code.windows(6) {
            let row = punct_is(&stmt, Some(w[0]), b'(')
                && is_id(w[1])
                && punct_is(&stmt, Some(w[2]), b',')
                && is_str(w[3])
                && punct_is(&stmt, Some(w[4]), b',')
                && is_str(w[5]);
            if !row {
                continue;
            }
            let value = || Some(String::from_utf8_lossy(&text(w[5])).into_owned());
            match text(w[3]).as_slice() {
                b"home" if facts.home.is_none() => facts.home = value(),
                b"siteurl" if facts.siteurl.is_none() => facts.siteurl = value(),
                _ => continue,
            }
            facts.options_table.get_or_insert_with(|| table.clone());
        }
    }
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs() -> Vec<Pair> {
        url_pairs("https://old.example.com/", "http://new.local")
    }

    fn rv(data: &str) -> String {
        replace_value(data.as_bytes(), &pairs())
            .map_or_else(|| data.to_owned(), |v| String::from_utf8(v).unwrap())
    }

    #[test]
    fn builds_pairs() {
        let p = url_pairs("https://old.com", "http://new.local");
        let shown: Vec<(String, String)> = p
            .iter()
            .map(|p| {
                (
                    String::from_utf8_lossy(&p.from).into_owned(),
                    String::from_utf8_lossy(&p.to).into_owned(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("https:\\/\\/old.com".into(), "http:\\/\\/new.local".into()),
                ("https://old.com".into(), "http://new.local".into()),
                ("http:\\/\\/old.com".into(), "http:\\/\\/new.local".into()),
                ("http://old.com".into(), "http://new.local".into()),
            ]
        );
        // HTTPS switch: only the other scheme changes.
        let on = url_pairs("http://blog.local", "https://blog.local");
        assert_eq!(on.len(), 2);
        assert_eq!(on[1].from, b"http://blog.local");
        assert!(url_pairs("http://a.local", "").is_empty());
    }

    #[test]
    fn replaces_text_at_address_boundaries() {
        assert_eq!(
            rv("see https://old.example.com/x"),
            "see http://new.local/x"
        );
        assert_eq!(rv("http://old.example.com"), "http://new.local");
        assert_eq!(rv("end http://old.example.com."), "end http://new.local.");
        assert_eq!(
            rv("https://old.example.com.au/x"),
            "https://old.example.com.au/x"
        );
        assert_eq!(
            rv("https://old.example.com:8080/"),
            "https://old.example.com:8080/"
        );
        assert_eq!(
            rv("https://old.example.com-shop"),
            "https://old.example.com-shop"
        );
        assert_eq!(
            rv(r#"{"url":"https:\/\/old.example.com\/a"}"#),
            r#"{"url":"http:\/\/new.local\/a"}"#
        );
        assert_eq!(rv("nothing here"), "nothing here");
    }

    #[test]
    fn keeps_serialized_lengths() {
        assert_eq!(
            rv(r#"s:28:"https://old.example.com/page";"#),
            r#"s:21:"http://new.local/page";"#
        );
        assert_eq!(
            rv(r#"a:2:{s:3:"url";s:23:"https://old.example.com";i:0;b:1;}"#),
            r#"a:2:{s:3:"url";s:16:"http://new.local";i:0;b:1;}"#
        );
        // An object, a float, null, and a serialized value inside a string.
        let inner = r#"a:1:{i:0;s:23:"https://old.example.com";}"#;
        let outer = format!(
            r#"O:8:"stdClass":3:{{s:1:"a";d:0.5;s:1:"b";N;s:1:"c";s:{}:"{inner}";}}"#,
            inner.len()
        );
        let want_inner = r#"a:1:{i:0;s:16:"http://new.local";}"#;
        assert_eq!(
            rv(&outer),
            format!(
                r#"O:8:"stdClass":3:{{s:1:"a";d:0.5;s:1:"b";N;s:1:"c";s:{}:"{want_inner}";}}"#,
                want_inner.len()
            )
        );
        // Multibyte text: lengths are bytes.
        assert_eq!(
            rv(r#"s:27:"é https://old.example.com/";"#),
            r#"s:20:"é http://new.local/";"#
        );
        // Broken lengths: replaced as text (as WP-CLI does).
        assert_eq!(
            rv(r#"s:99:"https://old.example.com";"#),
            r#"s:99:"http://new.local";"#
        );
    }

    #[test]
    fn string_literals_round_trip() {
        let raw = br#"it\'s \"x\" \\ \n\r\t\0\Z 50\% a''b"#;
        let v = unescape(raw, b'\'');
        assert_eq!(v, b"it's \"x\" \\ \n\r\t\0\x1a 50\\% a'b");
        let back = escape(&v, b'\'');
        assert_eq!(unescape(&back[1..back.len() - 1], b'\''), v);
    }

    fn rewrite(sql: &str, sanitize: bool) -> (String, Stats) {
        let mut out = Vec::new();
        let stats = Rewrite {
            pairs: pairs(),
            sanitize,
            prefix: None,
        }
        .run(sql.as_bytes(), &mut out)
        .unwrap();
        (String::from_utf8(out).unwrap(), stats)
    }

    const DUMP: &str = "-- MySQL dump 10.13\n\
/*!40101 SET NAMES utf8mb4 */;\n\
SET @@GLOBAL.GTID_PURGED=/*!80000 '+'*/ 'abc:1-5';\n\
CREATE DATABASE /*!32312 IF NOT EXISTS*/ `olddb` /*!40100 DEFAULT CHARACTER SET utf8mb4 */;\n\
USE `olddb`;\n\
DROP TABLE IF EXISTS `wp_options`;\n\
CREATE TABLE `wp_options` (\n  `option_id` bigint unsigned NOT NULL AUTO_INCREMENT,\n  `option_name` varchar(191) NOT NULL DEFAULT '',\n  `option_value` longtext NOT NULL\n);\n\
CREATE TABLE IF NOT EXISTS `wp_posts` (`ID` bigint);\n\
INSERT INTO `wp_options` VALUES (1,'siteurl','https://old.example.com','yes'),(2,'home','https://old.example.com','yes'),(3,'widget','a:1:{s:3:\\\"url\\\";s:28:\\\"https://old.example.com/shop\\\";}','yes'),(4,'note','it\\'s; fine -- not a comment','no');\n\
DELIMITER ;;\n\
/*!50003 CREATE*/ /*!50017 DEFINER=`root`@`localhost`*/ /*!50003 TRIGGER t BEFORE INSERT ON wp_posts FOR EACH ROW BEGIN SET NEW.ID = NEW.ID; END */;;\n\
DELIMITER ;\n\
/*!50013 DEFINER='admin'@'%' SQL SECURITY DEFINER */\n\
CREATE VIEW v AS SELECT 1;\n";

    #[test]
    fn rewrites_a_dump() {
        let (out, stats) = rewrite(DUMP, true);
        assert_eq!(stats.statements_skipped, 3, "{out}");
        assert_eq!(stats.definers_removed, 2, "{out}");
        assert_eq!(stats.values_changed, 3, "{out}");
        assert!(
            !out.contains("GTID_PURGED") && !out.contains("olddb"),
            "{out}"
        );
        assert!(
            out.contains("(1,'siteurl','http://new.local','yes')"),
            "{out}"
        );
        assert!(
            out.contains(r#"'a:1:{s:3:\"url\";s:21:\"http://new.local/shop\";}'"#),
            "{out}"
        );
        assert!(out.contains("'it\\'s; fine -- not a comment'"), "{out}");
        assert!(
            out.contains("/*!50003 CREATE*/ /*!50017 */ /*!50003 TRIGGER"),
            "{out}"
        );
        assert!(
            out.contains("SET NEW.ID = NEW.ID; END */;;\nDELIMITER ;\n"),
            "{out}"
        );
        assert!(out.contains("/*!50013  SQL SECURITY DEFINER */"), "{out}");
        // Untouched without sanitizing; byte-identical without replacements.
        let (kept, s) = rewrite(DUMP, false);
        assert_eq!((s.statements_skipped, s.definers_removed), (0, 0));
        assert!(kept.contains("DEFINER=`root`@`localhost`") && kept.contains("USE `olddb`;"));
        let mut same = Vec::new();
        Rewrite::default().run(DUMP.as_bytes(), &mut same).unwrap();
        assert_eq!(same, DUMP.as_bytes());
    }

    /// As All-in-One WP Migration writes it: every value quoted, tables
    /// named with a placeholder prefix, also inside option and meta names.
    const WPRESS_DUMP: &str = "DROP TABLE IF EXISTS `SERVMASK_PREFIX_options`;\n\
CREATE TABLE `SERVMASK_PREFIX_options` (`option_id` bigint, `option_name` varchar(191), `option_value` longtext, KEY `SERVMASK_PREFIX_x` (`option_name`));\n\
CREATE TABLE `SERVMASK_PREFIX_posts` (`ID` bigint);\n\
START TRANSACTION;\n\
INSERT INTO `SERVMASK_PREFIX_options` VALUES ('1','siteurl','https://old.example.com','yes'),('2','home','https://old.example.com','yes'),('3','SERVMASK_PREFIX_user_roles','a:1:{s:1:\\\"t\\\";s:24:\\\"SERVMASK_PREFIX_settings\\\";}','yes');\n\
COMMIT;\n";

    #[test]
    fn replaces_a_table_prefix() {
        let facts = scan(WPRESS_DUMP.as_bytes(), None).unwrap();
        assert_eq!(facts.table_prefix().as_deref(), Some("SERVMASK_PREFIX_"));
        assert_eq!(facts.home.as_deref(), Some("https://old.example.com"));
        let mut out = Vec::new();
        Rewrite {
            pairs: pairs(),
            sanitize: true,
            prefix: Some(Pair::prefix("SERVMASK_PREFIX_", "wp_")),
        }
        .run(WPRESS_DUMP.as_bytes(), &mut out)
        .unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(!out.contains("SERVMASK"), "{out}");
        assert!(
            out.contains("CREATE TABLE `wp_options`") && out.contains("KEY `wp_x`"),
            "{out}"
        );
        assert!(
            out.contains("('3','wp_user_roles','a:1:{s:1:\\\"t\\\";s:11:\\\"wp_settings\\\";}'"),
            "{out}"
        );
        assert!(
            out.contains("('2','home','http://new.local','yes')"),
            "{out}"
        );
        let again = scan(out.as_bytes(), None).unwrap();
        assert_eq!(again.table_prefix().as_deref(), Some("wp_"));
    }

    #[test]
    fn scans_a_dump() {
        let facts = scan(DUMP.as_bytes(), None).unwrap();
        assert_eq!(facts.tables, ["wp_options", "wp_posts"]);
        assert_eq!(facts.home.as_deref(), Some("https://old.example.com"));
        assert_eq!(facts.siteurl.as_deref(), Some("https://old.example.com"));
        assert_eq!(facts.table_prefix().as_deref(), Some("wp_"));
        let other = scan(DUMP.as_bytes(), Some("shop_")).unwrap();
        assert_eq!((other.table_prefix(), other.home), (None, None));
    }
}
