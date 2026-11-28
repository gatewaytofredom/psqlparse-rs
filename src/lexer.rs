//! O(N) SQL lexer with runtime-dispatched SIMD byte scanning.

use std::collections::HashMap;

use crate::keywords::{lookup_keyword, TokenKind};
use crate::simd::{find_byte, find_either};

/// A single lexed token referencing a slice of the input `&str`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexToken<'a> {
    pub kind: TokenKind,
    pub value: &'a str,
}

#[inline]
fn is_ident_start_char(c: char) -> bool {
    c.is_ascii_alphabetic()
        || matches!(
            c,
            '\u{00C0}'..='\u{00D6}'
                | '\u{00D8}'..='\u{00DC}'
                | '\u{00E0}'..='\u{00F6}'
                | '\u{00F8}'..='\u{00FC}'
        )
}

#[inline]
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[inline]
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[inline]
fn is_not_ident_start_or_underscore(c: char) -> bool {
    c != '_' && !is_ident_start_char(c)
}

#[inline]
fn char_before(s: &str, pos: usize) -> Option<char> {
    if pos == 0 {
        None
    } else {
        s[..pos].chars().next_back()
    }
}

#[inline]
fn char_at(s: &str, pos: usize) -> Option<char> {
    s[pos..].chars().next()
}

#[inline]
fn scan_word_end(s: &str, mut pos: usize) -> usize {
    let bytes = s.as_bytes();
    while pos < bytes.len() {
        let b = bytes[pos];
        if b < 0x80 {
            if is_word_byte(b) {
                pos += 1;
            } else {
                break;
            }
        } else if let Some(c) = char_at(s, pos) {
            if is_word_char(c) {
                pos += c.len_utf8();
            } else {
                break;
            }
        } else {
            break;
        }
    }
    pos
}

#[inline]
fn scan_word_dollar_hash_end(s: &str, mut pos: usize) -> usize {
    let bytes = s.as_bytes();
    while pos < bytes.len() {
        let b = bytes[pos];
        if b < 0x80 {
            if is_word_byte(b) || b == b'$' || b == b'#' {
                pos += 1;
            } else {
                break;
            }
        } else if let Some(c) = char_at(s, pos) {
            if is_word_char(c) {
                pos += c.len_utf8();
            } else {
                break;
            }
        } else {
            break;
        }
    }
    pos
}

/// Pre-scanned closer positions for `/* ... */` and `$tag$ ... $tag$` in O(N).
struct DelimitedIndex<'a> {
    comment_closes: Vec<usize>,
    dollar_closers: HashMap<&'a str, Vec<(usize, usize)>>,
}

impl<'a> DelimitedIndex<'a> {
    fn build(text: &'a str, has_dollar: bool, has_comment: bool) -> Self {
        let bytes = text.as_bytes();
        let len = bytes.len();
        let mut comment_closes = Vec::new();
        let mut dollar_closers: HashMap<&'a str, Vec<(usize, usize)>> = HashMap::new();

        if has_comment {
            let mut i = 0;
            while i + 1 < len {
                let p = find_byte(bytes, i, b'*');
                if p + 1 >= len {
                    break;
                }
                if bytes[p + 1] == b'/' {
                    comment_closes.push(p);
                    i = p + 2;
                } else {
                    i = p + 1;
                }
            }
        }

        if has_dollar {
            let mut i = 0;
            while i < len {
                let p = find_byte(bytes, i, b'$');
                if p >= len {
                    break;
                }
                if let Some(end) = match_dollar_tag(text, p) {
                    let tag = &text[p..end];
                    dollar_closers.entry(tag).or_default().push((p, end));
                }
                i = p + 1;
            }
        }

        Self {
            comment_closes,
            dollar_closers,
        }
    }

    #[inline]
    fn resolve_comment(&self, opener_end: usize) -> Option<usize> {
        let idx = self.comment_closes.partition_point(|&c| c < opener_end);
        self.comment_closes.get(idx).map(|&c| c + 2)
    }

    #[inline]
    fn resolve_dollar(&self, tag: &str, opener_end: usize) -> Option<usize> {
        let list = self.dollar_closers.get(tag)?;
        let idx = list.partition_point(|&(start, _)| start < opener_end);
        list.get(idx).map(|&(_, end)| end)
    }
}

#[inline]
fn match_dollar_tag(text: &str, pos: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.get(pos) != Some(&b'$') {
        return None;
    }
    let mut p = pos + 1;
    if p >= bytes.len() {
        return None;
    }
    if bytes[p] == b'$' {
        return Some(p + 1);
    }
    let first = char_at(text, p)?;
    if first != '_' && !is_ident_start_char(first) {
        return None;
    }
    p += first.len_utf8();
    p = scan_word_end(text, p);
    if bytes.get(p) == Some(&b'$') {
        Some(p + 1)
    } else {
        None
    }
}

/// Skip horizontal whitespace (spaces/tabs/etc. excluding `\r` and `\n`), matching `\s*` on same line or across whitespace.
#[inline]
fn skip_ws_all(s: &str, mut pos: usize) -> usize {
    let bytes = s.as_bytes();
    while pos < bytes.len() {
        let b = bytes[pos];
        if b == b' ' || b == b'\t' {
            pos = crate::simd::skip_spaces_tabs(bytes, pos);
        } else if b < 0x80 {
            if b.is_ascii_whitespace() {
                pos += 1;
            } else {
                break;
            }
        } else if let Some(c) = char_at(s, pos) {
            if c.is_whitespace() {
                pos += c.len_utf8();
            } else {
                break;
            }
        } else {
            break;
        }
    }
    pos
}

/// Map a character to its uppercase ASCII byte under Python's `re.IGNORECASE | re.UNICODE`.
#[inline]
fn py_re_upper_char(c: char) -> u8 {
    if c.is_ascii() {
        (c as u8).to_ascii_uppercase()
    } else {
        match c {
            '\u{0130}' | '\u{0131}' => b'I', // İ, ı
            '\u{017F}' => b'S',              // ſ
            '\u{212A}' => b'K',              // K
            _ => 0,
        }
    }
}

/// Fast-path first-byte uppercase under Python's `re.IGNORECASE | re.UNICODE`.
#[inline]
fn py_re_upper_byte(s: &str, pos: usize) -> u8 {
    let b = s.as_bytes()[pos];
    if b < 0x80 {
        b.to_ascii_uppercase()
    } else {
        char_at(s, pos).map_or(0, py_re_upper_char)
    }
}

/// Match a case-insensitive ASCII keyword followed by a word boundary `\b`.
#[inline]
fn match_kw_ci(s: &str, pos: usize, kw: &[u8]) -> Option<usize> {
    let bytes = s.as_bytes();
    let end =
        if pos + kw.len() <= bytes.len() && bytes[pos..pos + kw.len()].eq_ignore_ascii_case(kw) {
            pos + kw.len()
        } else {
            // Fallback for Python re.IGNORECASE | re.UNICODE non-ASCII folds (İ, ı, ſ, K)
            let mut p = pos;
            for &target in kw {
                let c = char_at(s, p)?;
                if py_re_upper_char(c) != target {
                    return None;
                }
                p += c.len_utf8();
            }
            p
        };
    if end < bytes.len() {
        if let Some(c) = char_at(s, end) {
            if is_word_char(c) {
                return None;
            }
        }
    }
    Some(end)
}

/// Match `kw1 \s+ kw2 \b` (case-insensitive).
#[inline]
fn match_two_kw_ci(s: &str, pos: usize, kw1: &[u8], kw2: &[u8]) -> Option<usize> {
    let bytes = s.as_bytes();
    let end1 = pos + kw1.len();
    if end1 >= bytes.len() || !bytes[pos..end1].eq_ignore_ascii_case(kw1) {
        return None;
    }
    let after_ws = skip_ws_all(s, end1);
    if after_ws == end1 {
        return None;
    }
    match_kw_ci(s, after_ws, kw2)
}

/// Match multi-word keywords from `SQL_REGEX` starting at `pos`.
fn match_multiword_keyword(s: &str, pos: usize) -> Option<(TokenKind, usize)> {
    let bytes = s.as_bytes();
    let b0 = py_re_upper_byte(s, pos);

    match b0 {
        b'L' => {
            // (LEFT\s+|RIGHT\s+|FULL\s+)?(INNER\s+|OUTER\s+|STRAIGHT\s+)?JOIN\b
            // LATERAL\s+VIEW\s+(EXPLODE|INLINE|PARSE_URL_TUPLE|POSEXPLODE|STACK)\b
            // LIKE\b
            if let Some(end) = match_join_chain(s, pos) {
                return Some((TokenKind::Keyword, end));
            }
            if let Some(p1) = match_two_kw_start(s, pos, b"LATERAL") {
                if let Some(p2) = match_two_kw_start(s, p1, b"VIEW") {
                    for fn_kw in [
                        b"EXPLODE".as_slice(),
                        b"INLINE",
                        b"PARSE_URL_TUPLE",
                        b"POSEXPLODE",
                        b"STACK",
                    ] {
                        if let Some(end) = match_kw_ci(s, p2, fn_kw) {
                            return Some((TokenKind::Keyword, end));
                        }
                    }
                }
            }
            if let Some(end) = match_kw_ci(s, pos, b"LIKE") {
                return Some((TokenKind::OperatorComparison, end));
            }
        }
        b'R' => {
            if let Some(end) = match_join_chain(s, pos) {
                return Some((TokenKind::Keyword, end));
            }
            if let Some(end) = match_kw_ci(s, pos, b"RLIKE") {
                return Some((TokenKind::OperatorComparison, end));
            }
            if let Some(end) = match_regexp(s, pos) {
                return Some((TokenKind::OperatorComparison, end));
            }
        }
        b'F' | INNER_C | OUTER_O | STRAIGHT_S | CROSS_C | NATURAL_N | JOIN_J => {
            if let Some(end) = match_join_chain(s, pos) {
                return Some((TokenKind::Keyword, end));
            }
        }
        _ => {}
    }

    // Handle remaining cases cleanly by first byte
    match b0 {
        b'E' => {
            // END(\s+IF|\s+LOOP|\s+WHILE|\s+FOR|\s+CASE)?\b
            if let Some(end1) = match_kw_ci(s, pos, b"END") {
                let ws_end = skip_ws_all(s, end1);
                if ws_end > end1 {
                    for sub in [b"IF".as_slice(), b"LOOP", b"WHILE", b"FOR", b"CASE"] {
                        if let Some(end2) = match_kw_ci(s, ws_end, sub) {
                            return Some((TokenKind::Keyword, end2));
                        }
                    }
                }
                return Some((TokenKind::Keyword, end1));
            }
        }
        b'I' => {
            if let Some(end) = match_kw_ci(s, pos, b"ILIKE") {
                return Some((TokenKind::OperatorComparison, end));
            }
            // IF\s+(NOT\s+)?EXISTS\b
            if let Some(p1) = match_two_kw_start(s, pos, b"IF") {
                if let Some(p2) = match_two_kw_start(s, p1, b"NOT") {
                    if let Some(end) = match_kw_ci(s, p2, b"EXISTS") {
                        return Some((TokenKind::Keyword, end));
                    }
                }
                if let Some(end) = match_kw_ci(s, p1, b"EXISTS") {
                    return Some((TokenKind::Keyword, end));
                }
            }
        }
        b'N' => {
            // NOT\s+NULL\b
            if let Some(end) = match_two_kw_ci(s, pos, b"NOT", b"NULL") {
                return Some((TokenKind::Keyword, end));
            }
            // NULLS\s+(FIRST|LAST)\b
            if let Some(p1) = match_two_kw_start(s, pos, b"NULLS") {
                if let Some(end) =
                    match_kw_ci(s, p1, b"FIRST").or_else(|| match_kw_ci(s, p1, b"LAST"))
                {
                    return Some((TokenKind::KeywordOrder, end));
                }
            }
            // (NOT\s+)?(LIKE|ILIKE|RLIKE)\b
            if let Some(p1) = match_two_kw_start(s, pos, b"NOT") {
                if let Some(end) = match_kw_ci(s, p1, b"LIKE")
                    .or_else(|| match_kw_ci(s, p1, b"ILIKE"))
                    .or_else(|| match_kw_ci(s, p1, b"RLIKE"))
                {
                    return Some((TokenKind::OperatorComparison, end));
                }
                if let Some(end) = match_regexp(s, p1) {
                    return Some((TokenKind::OperatorComparison, end));
                }
            }
        }
        b'A' => {
            // (ASC|DESC)(\s+NULLS\s+(FIRST|LAST))?\b
            if let Some(end) = match_asc_desc(s, pos) {
                return Some((TokenKind::KeywordOrder, end));
            }
            // AT\s+TIME\s+ZONE\s+'[^']+'
            if let Some(end) = match_tz_cast(s, pos, b"AT") {
                return Some((TokenKind::KeywordTzCast, end));
            }
        }
        b'D' => {
            if let Some(end) = match_asc_desc(s, pos) {
                return Some((TokenKind::KeywordOrder, end));
            }
            if let Some(end) = match_two_kw_ci(s, pos, b"DOUBLE", b"PRECISION") {
                return Some((TokenKind::NameBuiltin, end));
            }
        }
        b'U' => {
            if let Some(end) = match_two_kw_ci(s, pos, b"UNION", b"ALL") {
                return Some((TokenKind::Keyword, end));
            }
        }
        b'C' => {
            // CREATE(\s+OR\s+REPLACE)?\b
            if let Some(end1) = match_kw_ci(s, pos, b"CREATE") {
                let ws1 = skip_ws_all(s, end1);
                if ws1 > end1 {
                    if let Some(p2) = match_two_kw_start(s, ws1, b"OR") {
                        if let Some(end2) = match_kw_ci(s, p2, b"REPLACE") {
                            return Some((TokenKind::KeywordDdl, end2));
                        }
                    }
                }
                return Some((TokenKind::KeywordDdl, end1));
            }
        }
        b'G' => {
            if let Some(end) = match_two_kw_ci(s, pos, b"GROUP", b"BY") {
                return Some((TokenKind::Keyword, end));
            }
            // GO(\s\d+)\b
            if bytes.len() >= pos + 4
                && bytes[pos..pos + 2].eq_ignore_ascii_case(b"GO")
                && bytes[pos + 2].is_ascii_whitespace()
                && bytes[pos + 3].is_ascii_digit()
            {
                let mut p = pos + 4;
                while p < bytes.len() && bytes[p].is_ascii_digit() {
                    p += 1;
                }
                if p == bytes.len() || char_at(s, p).is_none_or(|c| !is_word_char(c)) {
                    return Some((TokenKind::Keyword, p));
                }
            }
        }
        b'O' => {
            if let Some(end) = match_two_kw_ci(s, pos, b"ORDER", b"BY") {
                return Some((TokenKind::Keyword, end));
            }
        }
        b'P' => {
            if let Some(end) = match_two_kw_ci(s, pos, b"PRIMARY", b"KEY") {
                return Some((TokenKind::Keyword, end));
            }
        }
        b'H' => {
            if let Some(end) = match_two_kw_ci(s, pos, b"HANDLER", b"FOR") {
                return Some((TokenKind::Keyword, end));
            }
        }
        b'W' => {
            // WITH'\s+TIME\s+ZONE\s+'[^']+' (verbatim from sqlparse SQL_REGEX)
            if let Some(end) = match_tz_cast(s, pos, b"WITH'") {
                return Some((TokenKind::KeywordTzCast, end));
            }
        }
        _ => {}
    }
    None
}

const INNER_C: u8 = b'I';
const OUTER_O: u8 = b'O';
const STRAIGHT_S: u8 = b'S';
const CROSS_C: u8 = b'C';
const NATURAL_N: u8 = b'N';
const JOIN_J: u8 = b'J';

#[inline]
fn match_two_kw_start(s: &str, pos: usize, kw: &[u8]) -> Option<usize> {
    let bytes = s.as_bytes();
    let end = pos + kw.len();
    if end >= bytes.len() || !bytes[pos..end].eq_ignore_ascii_case(kw) {
        return None;
    }
    let after = skip_ws_all(s, end);
    if after > end {
        Some(after)
    } else {
        None
    }
}

fn match_join_chain(s: &str, pos: usize) -> Option<usize> {
    if let Some(end) = match_kw_ci(s, pos, b"JOIN") {
        return Some(end);
    }
    // (CROSS\s+|NATURAL\s+)?JOIN\b
    if let Some(p1) =
        match_two_kw_start(s, pos, b"CROSS").or_else(|| match_two_kw_start(s, pos, b"NATURAL"))
    {
        if let Some(end) = match_kw_ci(s, p1, b"JOIN") {
            return Some(end);
        }
    }
    // (LEFT\s+|RIGHT\s+|FULL\s+)?(INNER\s+|OUTER\s+|STRAIGHT\s+)?JOIN\b
    let mut p = pos;
    if let Some(p1) = match_two_kw_start(s, p, b"LEFT")
        .or_else(|| match_two_kw_start(s, p, b"RIGHT"))
        .or_else(|| match_two_kw_start(s, p, b"FULL"))
    {
        p = p1;
    }
    if let Some(p2) = match_two_kw_start(s, p, b"INNER")
        .or_else(|| match_two_kw_start(s, p, b"OUTER"))
        .or_else(|| match_two_kw_start(s, p, b"STRAIGHT"))
    {
        p = p2;
    }
    match_kw_ci(s, p, b"JOIN")
}

fn match_asc_desc(s: &str, pos: usize) -> Option<usize> {
    let end1 = match_kw_ci(s, pos, b"ASC").or_else(|| match_kw_ci(s, pos, b"DESC"))?;
    let ws1 = skip_ws_all(s, end1);
    if ws1 > end1 {
        if let Some(p2) = match_two_kw_start(s, ws1, b"NULLS") {
            if let Some(end2) = match_kw_ci(s, p2, b"FIRST").or_else(|| match_kw_ci(s, p2, b"LAST"))
            {
                return Some(end2);
            }
        }
    }
    Some(end1)
}

fn match_tz_cast(s: &str, pos: usize, prefix: &[u8]) -> Option<usize> {
    let p1 = match_two_kw_start(s, pos, prefix)?;
    let p2 = match_two_kw_start(s, p1, b"TIME")?;
    let p3 = match_two_kw_start(s, p2, b"ZONE")?;
    let bytes = s.as_bytes();
    if bytes.get(p3) != Some(&b'\'') {
        return None;
    }
    let close = find_byte(bytes, p3 + 1, b'\'');
    if close < bytes.len() && close > p3 + 1 {
        Some(close + 1)
    } else {
        None
    }
}

fn match_regexp(s: &str, pos: usize) -> Option<usize> {
    let end1 = match_kw_ci(s, pos, b"REGEXP")?;
    let ws1 = skip_ws_all(s, end1);
    if ws1 > end1 {
        if let Some(end2) = match_kw_ci(s, ws1, b"BINARY") {
            return Some(end2);
        }
    }
    Some(end1)
}

/// Match number literals: hex, sci float, float, int.
fn match_number(s: &str, pos: usize) -> Option<(TokenKind, usize)> {
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut p = pos;
    let has_minus = bytes[p] == b'-';
    if has_minus {
        p += 1;
        if p >= len {
            return None;
        }
    }

    // 1. -?0x[\dA-F]+
    if p + 2 < len
        && bytes[p] == b'0'
        && (bytes[p + 1] == b'x' || bytes[p + 1] == b'X')
        && bytes[p + 2].is_ascii_hexdigit()
    {
        let mut q = p + 3;
        while q < len && bytes[q].is_ascii_hexdigit() {
            q += 1;
        }
        return Some((TokenKind::NumberHex, q));
    }

    // 2. -?\d+(\.\d+)?E-?\d+
    if bytes[p].is_ascii_digit() {
        let mut q = p;
        while q < len && bytes[q].is_ascii_digit() {
            q += 1;
        }
        let int_end = q;
        if q + 1 < len && bytes[q] == b'.' && bytes[q + 1].is_ascii_digit() {
            q += 2;
            while q < len && bytes[q].is_ascii_digit() {
                q += 1;
            }
        }
        if q < len && (bytes[q] == b'e' || bytes[q] == b'E') {
            let mut e = q + 1;
            if e < len && bytes[e] == b'-' {
                e += 1;
            }
            if e < len && bytes[e].is_ascii_digit() {
                e += 1;
                while e < len && bytes[e].is_ascii_digit() {
                    e += 1;
                }
                return Some((TokenKind::NumberFloat, e));
            }
        }

        // 3. (?![_A-ZÀ-Ü])-?(\d+(\.\d*)|\.\d+)(?![_A-ZÀ-Ü])
        if int_end < len && bytes[int_end] == b'.' {
            let mut f = int_end + 1;
            while f < len && bytes[f].is_ascii_digit() {
                f += 1;
            }
            if f == len || char_at(s, f).is_none_or(is_not_ident_start_or_underscore) {
                return Some((TokenKind::NumberFloat, f));
            }
            if f > int_end + 1 {
                return Some((TokenKind::NumberFloat, f - 1));
            }
        }

        // 4. (?![_A-ZÀ-Ü])-?\d+(?![_A-ZÀ-Ü])
        if int_end == len || char_at(s, int_end).is_none_or(is_not_ident_start_or_underscore) {
            return Some((TokenKind::NumberInt, int_end));
        }
        if int_end > p + 1 {
            return Some((TokenKind::NumberInt, int_end - 1));
        }
        return None;
    }

    // .\d+ float
    if bytes[p] == b'.' && p + 1 < len && bytes[p + 1].is_ascii_digit() {
        let mut f = p + 2;
        while f < len && bytes[f].is_ascii_digit() {
            f += 1;
        }
        if f == len || char_at(s, f).is_none_or(is_not_ident_start_or_underscore) {
            return Some((TokenKind::NumberFloat, f));
        }
        if f > p + 2 {
            return Some((TokenKind::NumberFloat, f - 1));
        }
    }

    None
}

/// Tokenize SQL string into a `Vec<LexToken<'_>>` in O(N) time.
pub fn tokenize_str(text: &str) -> Vec<LexToken<'_>> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    if len == 0 {
        return Vec::new();
    }

    let has_dollar = find_byte(bytes, 0, b'$') < len;
    let has_comment = {
        let mut idx = 0;
        let mut found = false;
        while idx + 1 < len {
            let p = find_byte(bytes, idx, b'/');
            if p + 1 >= len {
                break;
            }
            if bytes[p + 1] == b'*' {
                found = true;
                break;
            }
            idx = p + 1;
        }
        found
    };

    let delimited = if has_dollar || has_comment {
        Some(DelimitedIndex::build(text, has_dollar, has_comment))
    } else {
        None
    };

    let mut tokens = Vec::with_capacity((len / 3).max(16));
    let mut pos = 0;

    while pos < len {
        let b = bytes[pos];

        // 0. Check delimited spans ($tag$...$tag$, /*...*/)
        if let Some(ref delim) = delimited {
            if b == b'$' {
                let prev_ok =
                    char_before(text, pos).is_none_or(|c| !is_word_char(c) && c != '"' && c != '$');
                if prev_ok {
                    if let Some(open_end) = match_dollar_tag(text, pos) {
                        let tag = &text[pos..open_end];
                        if let Some(close_end) = delim.resolve_dollar(tag, open_end) {
                            tokens.push(LexToken {
                                kind: TokenKind::Literal,
                                value: &text[pos..close_end],
                            });
                            pos = close_end;
                            continue;
                        }
                    }
                }
            } else if b == b'/' && pos + 1 < len && bytes[pos + 1] == b'*' {
                let (opener_end, kind) = if pos + 2 < len && bytes[pos + 2] == b'+' {
                    (pos + 3, TokenKind::CommentMultilineHint)
                } else {
                    (pos + 2, TokenKind::CommentMultiline)
                };
                if let Some(close_end) = delim.resolve_comment(opener_end) {
                    tokens.push(LexToken {
                        kind,
                        value: &text[pos..close_end],
                    });
                    pos = close_end;
                    continue;
                }
            }
        }

        // 1. Single-line comments: (--|# )(\+)?.*?(\r\n|\r|\n|$)
        if (b == b'-' && pos + 1 < len && bytes[pos + 1] == b'-')
            || (b == b'#' && pos + 1 < len && bytes[pos + 1] == b' ')
        {
            let kind = if pos + 2 < len && bytes[pos + 2] == b'+' {
                TokenKind::CommentSingleHint
            } else {
                TokenKind::CommentSingle
            };
            let nl = find_either(bytes, pos + 2, b'\n', b'\r');
            let end = if nl < len {
                if bytes[nl] == b'\r' && nl + 1 < len && bytes[nl + 1] == b'\n' {
                    nl + 2
                } else {
                    nl + 1
                }
            } else {
                len
            };
            tokens.push(LexToken {
                kind,
                value: &text[pos..end],
            });
            pos = end;
            continue;
        }

        // 2. Newlines: (\r\n|\r|\n)
        if b == b'\r' {
            let end = if pos + 1 < len && bytes[pos + 1] == b'\n' {
                pos + 2
            } else {
                pos + 1
            };
            tokens.push(LexToken {
                kind: TokenKind::Newline,
                value: &text[pos..end],
            });
            pos = end;
            continue;
        }
        if b == b'\n' {
            tokens.push(LexToken {
                kind: TokenKind::Newline,
                value: &text[pos..pos + 1],
            });
            pos += 1;
            continue;
        }

        // 3. Whitespace: \s+? (1 char per token, matching sqlparse)
        if b < 0x80 && matches!(b, b' ' | b'\t' | 0x0B | 0x0C | 0x1C..=0x1F) {
            tokens.push(LexToken {
                kind: TokenKind::Whitespace,
                value: &text[pos..pos + 1],
            });
            pos += 1;
            continue;
        }
        if b >= 0x80 {
            if let Some(c) = char_at(text, pos) {
                if c.is_whitespace() {
                    let end = pos + c.len_utf8();
                    tokens.push(LexToken {
                        kind: TokenKind::Whitespace,
                        value: &text[pos..end],
                    });
                    pos = end;
                    continue;
                }
            }
        }

        // 4. := and :: and *
        if b == b':' && pos + 1 < len {
            if bytes[pos + 1] == b'=' {
                tokens.push(LexToken {
                    kind: TokenKind::Assignment,
                    value: &text[pos..pos + 2],
                });
                pos += 2;
                continue;
            }
            if bytes[pos + 1] == b':' {
                tokens.push(LexToken {
                    kind: TokenKind::Punctuation,
                    value: &text[pos..pos + 2],
                });
                pos += 2;
                continue;
            }
        }
        if b == b'*' {
            tokens.push(LexToken {
                kind: TokenKind::Wildcard,
                value: &text[pos..pos + 1],
            });
            pos += 1;
            continue;
        }

        // 5. Backtick identifier `(``|[^`])*`
        if b == b'`' {
            let mut p = pos + 1;
            let mut closed = false;
            while p < len {
                let q = find_byte(bytes, p, b'`');
                if q >= len {
                    break;
                }
                if q + 1 < len && bytes[q + 1] == b'`' {
                    p = q + 2;
                } else {
                    p = q + 1;
                    closed = true;
                    break;
                }
            }
            if closed {
                tokens.push(LexToken {
                    kind: TokenKind::Name,
                    value: &text[pos..p],
                });
                pos = p;
                continue;
            }
        }

        // 6. Acute accent identifier ´(´´|[^´])*´
        if b == 0xC2 && pos + 1 < len && bytes[pos + 1] == 0xB4 {
            let mut p = pos + 2;
            let mut closed = false;
            while p + 1 < len {
                if bytes[p] == 0xC2 && bytes[p + 1] == 0xB4 {
                    if p + 3 < len && bytes[p + 2] == 0xC2 && bytes[p + 3] == 0xB4 {
                        p += 4;
                    } else {
                        p += 2;
                        closed = true;
                        break;
                    }
                } else {
                    p += 1;
                }
            }
            if closed {
                tokens.push(LexToken {
                    kind: TokenKind::Name,
                    value: &text[pos..p],
                });
                pos = p;
                continue;
            }
        }

        // 7. Placeholders: ?, %(\(\w+\))?s, (?<!\w)[$:?]\w+
        if b == b'?' {
            tokens.push(LexToken {
                kind: TokenKind::NamePlaceholder,
                value: &text[pos..pos + 1],
            });
            pos += 1;
            continue;
        }
        if b == b'%' {
            if pos + 1 < len && bytes[pos + 1] == b's' {
                tokens.push(LexToken {
                    kind: TokenKind::NamePlaceholder,
                    value: &text[pos..pos + 2],
                });
                pos += 2;
                continue;
            }
            if pos + 2 < len && bytes[pos + 1] == b'(' {
                let w_end = scan_word_end(text, pos + 2);
                if w_end > pos + 2
                    && w_end + 1 < len
                    && bytes[w_end] == b')'
                    && bytes[w_end + 1] == b's'
                {
                    tokens.push(LexToken {
                        kind: TokenKind::NamePlaceholder,
                        value: &text[pos..w_end + 2],
                    });
                    pos = w_end + 2;
                    continue;
                }
            }
        }
        if (b == b'$' || b == b':')
            && !char_before(text, pos).is_some_and(is_word_char)
            && pos + 1 < len
            && char_at(text, pos + 1).is_some_and(is_word_char)
        {
            let end = scan_word_end(text, pos + 1);
            tokens.push(LexToken {
                kind: TokenKind::NamePlaceholder,
                value: &text[pos..end],
            });
            pos = end;
            continue;
        }

        // 8. Command: \\\w+
        if b == b'\\' && pos + 1 < len && char_at(text, pos + 1).is_some_and(is_word_char) {
            let end = scan_word_end(text, pos + 1);
            tokens.push(LexToken {
                kind: TokenKind::Command,
                value: &text[pos..end],
            });
            pos = end;
            continue;
        }

        // 9. Special keywords: (CASE|IN|VALUES|USING|FROM|AS)\b
        if let Some(end) = match_special_kw(text, pos) {
            tokens.push(LexToken {
                kind: TokenKind::Keyword,
                value: &text[pos..end],
            });
            pos = end;
            continue;
        }

        // 10. (@|##|#)[A-ZÀ-Ü]\w+
        if b == b'@' || b == b'#' {
            let prefix_len = if b == b'#' && pos + 1 < len && bytes[pos + 1] == b'#' {
                2
            } else {
                1
            };
            if pos + prefix_len < len {
                if let Some(c) = char_at(text, pos + prefix_len) {
                    if is_ident_start_char(c) {
                        let start_w = pos + prefix_len + c.len_utf8();
                        let end = scan_word_end(text, start_w);
                        if end > start_w {
                            tokens.push(LexToken {
                                kind: TokenKind::Name,
                                value: &text[pos..end],
                            });
                            pos = end;
                            continue;
                        }
                    }
                }
            }
        }

        // 11. [A-ZÀ-Ü]\w*(?=\s*\.(?!\d)), (?<=\.)[A-ZÀ-Ü]\w*, or [A-ZÀ-Ü]\w*(?=\()
        if let Some(c) = char_at(text, pos) {
            if is_ident_start_char(c) {
                let end = scan_word_end(text, pos + c.len_utf8());
                if char_before(text, pos) == Some('.') {
                    tokens.push(LexToken {
                        kind: TokenKind::Name,
                        value: &text[pos..end],
                    });
                    pos = end;
                    continue;
                }
                let after_ws = skip_ws_all(text, end);
                if after_ws < len
                    && bytes[after_ws] == b'.'
                    && (after_ws + 1 >= len || !bytes[after_ws + 1].is_ascii_digit())
                {
                    tokens.push(LexToken {
                        kind: TokenKind::Name,
                        value: &text[pos..end],
                    });
                    pos = end;
                    continue;
                }
                if end < len && bytes[end] == b'(' {
                    tokens.push(LexToken {
                        kind: TokenKind::Name,
                        value: &text[pos..end],
                    });
                    pos = end;
                    continue;
                }
            }
        }

        // 12. Numbers
        if b.is_ascii_digit() || b == b'-' || b == b'.' {
            if let Some((kind, end)) = match_number(text, pos) {
                tokens.push(LexToken {
                    kind,
                    value: &text[pos..end],
                });
                pos = end;
                continue;
            }
        }

        // 13. Single-quoted string: '(''|\\'|[^'])*'
        if b == b'\'' {
            let mut p = pos + 1;
            let mut closed = false;
            while p < len {
                let q = find_either(bytes, p, b'\'', b'\\');
                if q >= len {
                    break;
                }
                if bytes[q] == b'\\' {
                    if q + 1 < len && bytes[q + 1] == b'\'' {
                        p = q + 2;
                    } else {
                        p = q + 1;
                    }
                } else if q + 1 < len && bytes[q + 1] == b'\'' {
                    p = q + 2;
                } else {
                    p = q + 1;
                    closed = true;
                    break;
                }
            }
            if closed {
                tokens.push(LexToken {
                    kind: TokenKind::StringSingle,
                    value: &text[pos..p],
                });
                pos = p;
                continue;
            }
        }

        // 14. Double-quoted string: "(""|\\"|[^"])*" or (""|".*?[^\\]")
        if b == b'"' {
            let mut p = pos + 1;
            let mut closed = false;
            let mut last_quote_end: Option<usize> = None;
            while p < len {
                let q = find_either(bytes, p, b'"', b'\\');
                if q >= len {
                    break;
                }
                if bytes[q] == b'\\' {
                    if q + 1 < len && bytes[q + 1] == b'"' {
                        p = q + 2;
                    } else {
                        p = q + 1;
                    }
                } else if q + 1 < len && bytes[q + 1] == b'"' {
                    last_quote_end = Some(q + 1);
                    p = q + 2;
                } else {
                    p = q + 1;
                    closed = true;
                    break;
                }
            }
            if closed {
                tokens.push(LexToken {
                    kind: TokenKind::StringSymbol,
                    value: &text[pos..p],
                });
                pos = p;
                continue;
            }
            if let Some(end) = last_quote_end {
                tokens.push(LexToken {
                    kind: TokenKind::StringSymbol,
                    value: &text[pos..end],
                });
                pos = end;
                continue;
            }
        }

        // 15. Square-bracket identifier: (?<![\w\])])(\[[^\]\[]+\])
        if b == b'[' {
            let prev_bad =
                char_before(text, pos).is_some_and(|c| is_word_char(c) || c == ']' || c == ')');
            if !prev_bad {
                let q = find_either(bytes, pos + 1, b']', b'[');
                if q < len && bytes[q] == b']' && q > pos + 1 {
                    tokens.push(LexToken {
                        kind: TokenKind::Name,
                        value: &text[pos..q + 1],
                    });
                    pos = q + 1;
                    continue;
                }
            }
        }

        // 16. Multi-word keywords
        if b.is_ascii_alphabetic() {
            if let Some((kind, end)) = match_multiword_keyword(text, pos) {
                tokens.push(LexToken {
                    kind,
                    value: &text[pos..end],
                });
                pos = end;
                continue;
            }
        }

        // 17. \w[$#\w]* -> keyword lookup
        if char_at(text, pos).is_some_and(is_word_char) {
            let end = scan_word_dollar_hash_end(text, pos);
            let word = &text[pos..end];
            let kind = lookup_keyword(word);
            tokens.push(LexToken { kind, value: word });
            pos = end;
            continue;
        }

        // 18. Punctuation: [;:()\[\],\.]
        if matches!(b, b';' | b':' | b'(' | b')' | b'[' | b']' | b',' | b'.') {
            tokens.push(LexToken {
                kind: TokenKind::Punctuation,
                value: &text[pos..pos + 1],
            });
            pos += 1;
            continue;
        }

        // 19. JSON operators: (->>?|#>>?|@>|<@|\?\|?|\?&|\-|#\-)
        if let Some(end) = match_json_operator(bytes, pos) {
            tokens.push(LexToken {
                kind: TokenKind::Operator,
                value: &text[pos..end],
            });
            pos = end;
            continue;
        }

        // 20. Comparison operators: [<>=~!]+
        if matches!(b, b'<' | b'>' | b'=' | b'~' | b'!') {
            let mut end = pos + 1;
            while end < len && matches!(bytes[end], b'<' | b'>' | b'=' | b'~' | b'!') {
                end += 1;
            }
            tokens.push(LexToken {
                kind: TokenKind::OperatorComparison,
                value: &text[pos..end],
            });
            pos = end;
            continue;
        }

        // 21. Operators: [+/@#%^&|^-]+
        if matches!(
            b,
            b'+' | b'/' | b'@' | b'#' | b'%' | b'^' | b'&' | b'|' | b'-'
        ) {
            let mut end = pos + 1;
            while end < len
                && matches!(
                    bytes[end],
                    b'+' | b'/' | b'@' | b'#' | b'%' | b'^' | b'&' | b'|' | b'-'
                )
            {
                end += 1;
            }
            tokens.push(LexToken {
                kind: TokenKind::Operator,
                value: &text[pos..end],
            });
            pos = end;
            continue;
        }

        // 22. Error fallback: 1 char
        let char_len = char_at(text, pos).map_or(1, char::len_utf8);
        tokens.push(LexToken {
            kind: TokenKind::Error,
            value: &text[pos..pos + char_len],
        });
        pos += char_len;
    }

    tokens
}

#[inline]
fn match_special_kw(s: &str, pos: usize) -> Option<usize> {
    let b = py_re_upper_byte(s, pos);
    match b {
        b'C' => match_kw_ci(s, pos, b"CASE"),
        b'I' => match_kw_ci(s, pos, b"IN"),
        b'V' => match_kw_ci(s, pos, b"VALUES"),
        b'U' => match_kw_ci(s, pos, b"USING"),
        b'F' => match_kw_ci(s, pos, b"FROM"),
        b'A' => match_kw_ci(s, pos, b"AS"),
        _ => None,
    }
}

#[inline]
fn match_json_operator(bytes: &[u8], pos: usize) -> Option<usize> {
    let len = bytes.len();
    match bytes[pos] {
        b'-' => {
            if pos + 2 < len && bytes[pos + 1] == b'>' && bytes[pos + 2] == b'>' {
                Some(pos + 3)
            } else if pos + 1 < len && bytes[pos + 1] == b'>' {
                Some(pos + 2)
            } else {
                Some(pos + 1)
            }
        }
        b'#' => {
            if pos + 2 < len && bytes[pos + 1] == b'>' && bytes[pos + 2] == b'>' {
                Some(pos + 3)
            } else if pos + 1 < len && (bytes[pos + 1] == b'>' || bytes[pos + 1] == b'-') {
                Some(pos + 2)
            } else {
                None
            }
        }
        b'@' if pos + 1 < len && bytes[pos + 1] == b'>' => Some(pos + 2),
        b'<' if pos + 1 < len && bytes[pos + 1] == b'@' => Some(pos + 2),
        b'?' => {
            if pos + 1 < len && (bytes[pos + 1] == b'|' || bytes[pos + 1] == b'&') {
                Some(pos + 2)
            } else {
                Some(pos + 1)
            }
        }
        _ => None,
    }
}
