//! Fast Rust StatementSplitter matching `sqlparse.engine.statement_splitter`.

use crate::keywords::TokenKind;
use crate::lexer::{tokenize_str, LexToken};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Declare,
    Begin,
    If,
    Case,
    For,
    While,
    Loop,
}

struct SplitterState {
    block_stack: Vec<BlockKind>,
    unconfirmed_start: Option<BlockKind>,
    is_create: bool,
    seen_begin: bool,
    consume_ws: bool,
    level: isize,
}

impl SplitterState {
    fn new() -> Self {
        Self {
            block_stack: Vec::with_capacity(8),
            unconfirmed_start: None,
            is_create: false,
            seen_begin: false,
            consume_ws: false,
            level: 0,
        }
    }

    fn reset(&mut self) {
        self.block_stack.clear();
        self.unconfirmed_start = None;
        self.is_create = false;
        self.seen_begin = false;
        self.consume_ws = false;
        self.level = 0;
    }

    #[inline]
    fn is_keyword_kind(kind: TokenKind) -> bool {
        matches!(
            kind,
            TokenKind::Keyword
                | TokenKind::KeywordCte
                | TokenKind::KeywordDcl
                | TokenKind::KeywordDdl
                | TokenKind::KeywordDml
                | TokenKind::KeywordOrder
                | TokenKind::KeywordTzCast
        )
    }

    fn handle_nested_block(&mut self, upper: &str) -> Option<isize> {
        match upper {
            "FOR" => {
                self.unconfirmed_start = Some(BlockKind::For);
                Some(0)
            }
            "WHILE" => {
                self.unconfirmed_start = Some(BlockKind::While);
                Some(0)
            }
            "LOOP" | "DO" => {
                if matches!(
                    self.unconfirmed_start,
                    Some(BlockKind::For | BlockKind::While)
                ) {
                    if let Some(start) = self.unconfirmed_start.take() {
                        self.block_stack.push(start);
                    }
                    return Some(1);
                }
                if upper == "LOOP" {
                    self.block_stack.push(BlockKind::Loop);
                    return Some(1);
                }
                None
            }
            "IF" => {
                self.block_stack.push(BlockKind::If);
                Some(1)
            }
            "CASE" => {
                self.block_stack.push(BlockKind::Case);
                Some(1)
            }
            _ => None,
        }
    }

    fn handle_closing_keyword(&mut self, upper: &str) -> isize {
        match upper {
            "END IF" => {
                if self.block_stack.last() == Some(&BlockKind::If) {
                    self.block_stack.pop();
                    return -1;
                }
                0
            }
            "END FOR" => {
                if self.block_stack.last() == Some(&BlockKind::For) {
                    self.block_stack.pop();
                    return -1;
                }
                0
            }
            "END WHILE" => {
                if self.block_stack.last() == Some(&BlockKind::While) {
                    self.block_stack.pop();
                    return -1;
                }
                0
            }
            "END LOOP" => {
                if matches!(
                    self.block_stack.last(),
                    Some(BlockKind::Loop | BlockKind::For | BlockKind::While)
                ) {
                    self.block_stack.pop();
                    return -1;
                }
                0
            }
            "END CASE" => {
                if self.block_stack.last() == Some(&BlockKind::Case) {
                    self.block_stack.pop();
                    return -1;
                }
                0
            }
            "END" => {
                if !self.block_stack.is_empty() {
                    self.block_stack.pop();
                }
                -1
            }
            _ => 0,
        }
    }

    fn change_splitlevel(&mut self, kind: TokenKind, value: &str) -> isize {
        if kind == TokenKind::Punctuation && value == ";" {
            self.unconfirmed_start = None;
            if self.seen_begin {
                self.seen_begin = false;
                if self.block_stack.last() == Some(&BlockKind::Begin) {
                    self.block_stack.pop();
                    return -1;
                }
            }
            return 0;
        }
        if kind == TokenKind::Punctuation && value == "(" {
            return 1;
        }
        if kind == TokenKind::Punctuation && value == ")" {
            return -1;
        }

        if !Self::is_keyword_kind(kind) {
            // Check transaction keyword after BEGIN when kind is Name
            if self.seen_begin && kind == TokenKind::Name {
                let upper = value.to_ascii_uppercase();
                if matches!(
                    upper.as_str(),
                    "TRANSACTION"
                        | "WORK"
                        | "TRAN"
                        | "DISTRIBUTED"
                        | "DEFERRED"
                        | "IMMEDIATE"
                        | "EXCLUSIVE"
                ) {
                    self.seen_begin = false;
                    if self.block_stack.last() == Some(&BlockKind::Begin) {
                        self.block_stack.pop();
                        return -1;
                    }
                }
            }
            return 0;
        }

        let upper = value.to_ascii_uppercase();

        if kind == TokenKind::KeywordDdl && upper.starts_with("CREATE") {
            self.is_create = true;
            return 0;
        }

        if upper == "DECLARE" && self.is_create && self.block_stack.is_empty() {
            self.block_stack.push(BlockKind::Declare);
            return 1;
        }

        if upper == "BEGIN" {
            self.seen_begin = true;
            if self.block_stack.last() == Some(&BlockKind::Declare) {
                self.block_stack.pop();
                self.block_stack.push(BlockKind::Begin);
                return 0;
            }
            self.block_stack.push(BlockKind::Begin);
            return 1;
        }

        if self.seen_begin
            && kind == TokenKind::Keyword
            && matches!(
                upper.as_str(),
                "TRANSACTION"
                    | "WORK"
                    | "TRAN"
                    | "DISTRIBUTED"
                    | "DEFERRED"
                    | "IMMEDIATE"
                    | "EXCLUSIVE"
            )
        {
            self.seen_begin = false;
            if self.block_stack.last() == Some(&BlockKind::Begin) {
                self.block_stack.pop();
                return -1;
            }
            return 0;
        }

        if self.block_stack.contains(&BlockKind::Begin) {
            if let Some(res) = self.handle_nested_block(&upper) {
                return res;
            }
        }

        self.handle_closing_keyword(&upper)
    }
}

/// Split SQL text into statements directly in Rust without Python Token allocations.
pub fn split_sql(text: &str, strip_semicolon: bool) -> Vec<String> {
    let tokens = tokenize_str(text);
    let mut state = SplitterState::new();
    let mut stmts = Vec::new();
    let mut current: Vec<LexToken<'_>> = Vec::new();

    for tok in tokens {
        let is_eos_skip = matches!(
            tok.kind,
            TokenKind::Whitespace | TokenKind::Newline | TokenKind::CommentSingle
        );
        if state.consume_ws && !is_eos_skip {
            stmts.push(finalize_stmt(&current, strip_semicolon));
            current.clear();
            state.reset();
        }

        state.level += state.change_splitlevel(tok.kind, tok.value);
        current.push(tok);

        if tok.kind == TokenKind::Punctuation && tok.value == ";" {
            state.seen_begin = false;
            if state.level <= 0 && !state.block_stack.contains(&BlockKind::Begin) {
                state.consume_ws = true;
            }
        } else if is_go_keyword(tok) {
            state.consume_ws = true;
        } else if !matches!(
            tok.kind,
            TokenKind::Whitespace
                | TokenKind::Newline
                | TokenKind::CommentSingle
                | TokenKind::CommentMultiline
                | TokenKind::CommentSingleHint
                | TokenKind::CommentMultilineHint
        ) && !(SplitterState::is_keyword_kind(tok.kind)
            && tok.value.eq_ignore_ascii_case("BEGIN"))
        {
            state.seen_begin = false;
        }
    }

    if !current.is_empty()
        && !current
            .iter()
            .all(|t| matches!(t.kind, TokenKind::Whitespace | TokenKind::Newline))
    {
        stmts.push(finalize_stmt(&current, strip_semicolon));
    }

    stmts
}

#[inline]
fn is_go_keyword(tok: LexToken<'_>) -> bool {
    SplitterState::is_keyword_kind(tok.kind) && tok.value.split_whitespace().next() == Some("GO")
}

#[inline]
fn py_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || matches!(c, '\x1c'..='\x1f'))
}

fn finalize_stmt(tokens: &[LexToken<'_>], strip_semicolon: bool) -> String {
    let mut end = tokens.len();
    if strip_semicolon {
        // Match StripTrailingSemicolonFilter: walk backwards skipping whitespace/newline,
        // and if we hit `;` replace it (by truncating up to it, or replacing with nothing
        // while keeping trailing whitespace/comments after it).
        let mut semi_idx = None;
        for (i, t) in tokens.iter().enumerate().rev() {
            if matches!(t.kind, TokenKind::Whitespace | TokenKind::Newline) {
                continue;
            }
            if t.kind == TokenKind::Punctuation && t.value == ";" {
                semi_idx = Some(i);
            }
            break;
        }
        if let Some(idx) = semi_idx {
            let mut out = String::new();
            for (i, t) in tokens.iter().enumerate() {
                if i != idx {
                    out.push_str(t.value);
                }
            }
            return py_trim(&out).to_string();
        }
    }
    let mut out = String::new();
    for t in &tokens[..end] {
        out.push_str(t.value);
    }
    let _ = &mut end;
    py_trim(&out).to_string()
}
