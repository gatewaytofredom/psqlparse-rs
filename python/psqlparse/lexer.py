"""SQL Lexer backed by Rust/SIMD runtime-dispatched scanner."""

from __future__ import annotations

import re
from collections.abc import Generator, Iterable
from io import TextIOBase
from threading import Lock
from typing import Any

from psqlparse import _psqlparse, keywords, tokens
from psqlparse.utils import consume

# Maps Rust TokenKind u8 IDs (src/keywords.rs) to psqlparse.tokens singletons.
_KIND_MAP: tuple[tokens._TokenType, ...] = (
    tokens.Error,  # 0
    tokens.Whitespace,  # 1
    tokens.Newline,  # 2
    tokens.Keyword,  # 3
    tokens.Keyword.CTE,  # 4
    tokens.Keyword.DCL,  # 5
    tokens.Keyword.DDL,  # 6
    tokens.Keyword.DML,  # 7
    tokens.Keyword.Order,  # 8
    tokens.Keyword.TZCast,  # 9
    tokens.Name,  # 10
    tokens.Name.Builtin,  # 11
    tokens.Name.Placeholder,  # 12
    tokens.Literal,  # 13
    tokens.String.Single,  # 14
    tokens.String.Symbol,  # 15
    tokens.Number.Hexadecimal,  # 16
    tokens.Number.Float,  # 17
    tokens.Number.Integer,  # 18
    tokens.Punctuation,  # 19
    tokens.Operator,  # 20
    tokens.Operator.Comparison,  # 21
    tokens.Wildcard,  # 22
    tokens.Comment.Single,  # 23
    tokens.Comment.Single.Hint,  # 24
    tokens.Comment.Multiline,  # 25
    tokens.Comment.Multiline.Hint,  # 26
    tokens.Assignment,  # 27
    tokens.Command,  # 28
)


class Lexer:
    """The Lexer supports configurable syntax.
    To add support for additional keywords, use the `add_keywords` method.
    """

    _default_instance: Lexer | None = None
    _lock = Lock()

    def __init__(self) -> None:
        self._SQL_REGEX: list[tuple[Any, Any]] = []
        self._keywords: list[dict[str, tokens._TokenType]] = []
        self._is_default = False

    @classmethod
    def get_default_instance(cls) -> Lexer:
        """Returns the lexer instance used internally by the core functions."""
        with cls._lock:
            if cls._default_instance is None:
                cls._default_instance = cls()
                cls._default_instance.default_initialization()
        return cls._default_instance

    def default_initialization(self) -> None:
        """Initialize the lexer with default dictionaries."""
        self.clear()
        self.set_SQL_REGEX(keywords.SQL_REGEX)
        self.add_keywords(keywords.KEYWORDS_COMMON)
        self.add_keywords(keywords.KEYWORDS_ORACLE)
        self.add_keywords(keywords.KEYWORDS_MYSQL)
        self.add_keywords(keywords.KEYWORDS_PLPGSQL)
        self.add_keywords(keywords.KEYWORDS_HQL)
        self.add_keywords(keywords.KEYWORDS_MSACCESS)
        self.add_keywords(keywords.KEYWORDS_SNOWFLAKE)
        self.add_keywords(keywords.KEYWORDS_BIGQUERY)
        self.add_keywords(keywords.KEYWORDS)
        self._is_default = True

    def clear(self) -> None:
        """Clear all syntax configurations."""
        self._SQL_REGEX = []
        self._keywords = []
        self._is_default = False

    def set_SQL_REGEX(self, SQL_REGEX: Iterable[tuple[str, Any]]) -> None:
        """Set the list of regex that will parse the SQL."""
        self._is_default = False
        flags = re.IGNORECASE | re.UNICODE
        self._SQL_REGEX = [(re.compile(rx, flags).match, tt) for rx, tt in SQL_REGEX]

    def add_keywords(self, kw_dict: dict[str, tokens._TokenType]) -> None:
        """Add keyword dictionaries."""
        self._is_default = False
        self._keywords.append(kw_dict)

    def is_keyword(self, value: str) -> tuple[tokens._TokenType, str]:
        """Checks for a keyword."""
        val = value.upper()
        for kwdict in self._keywords:
            if val in kwdict:
                return kwdict[val], value
        return tokens.Name, value

    def get_tokens(
        self, text: str | bytes | bytearray | TextIOBase, encoding: str | None = None
    ) -> Generator[tuple[tokens._TokenType, str], None, None]:
        """Return an iterable of (tokentype, value) pairs generated from `text`."""
        if isinstance(text, TextIOBase):
            text = text.read()

        if self._is_default and isinstance(text, (str, bytes, bytearray)):
            kind_map = _KIND_MAP
            for kind_id, value in _psqlparse.tokenize_raw(text, encoding):
                yield kind_map[kind_id], value
            return

        if isinstance(text, str):
            pass
        elif isinstance(text, (bytes, bytearray)):
            raw = bytes(text)
            if encoding:
                text = raw.decode(encoding)
            else:
                try:
                    text = raw.decode("utf-8")
                except UnicodeDecodeError:
                    text = raw.decode("unicode-escape")
        else:
            raise TypeError(f"Expected text or file-like object, got {type(text)!r}")

        delimited_spans = keywords.find_delimited_spans(text)  # type: ignore[no-untyped-call]
        span_openers = delimited_spans.openers

        iterable = enumerate(text)
        for pos, char in iterable:
            if pos in span_openers:
                resolved = delimited_spans.resolve(pos)
                if resolved is not None:
                    end, ttype = resolved
                    yield ttype, text[pos:end]
                    consume(iterable, end - pos - 1)
                    continue

            for rexmatch, action in self._SQL_REGEX:
                m = rexmatch(text, pos)
                if not m:
                    continue
                if isinstance(action, tokens._TokenType):
                    yield action, m.group()
                elif action is keywords.PROCESS_AS_KEYWORD:
                    yield self.is_keyword(m.group())

                consume(iterable, m.end() - pos - 1)
                break
            else:
                yield tokens.Error, char


def tokenize(
    sql: str | bytes | bytearray | TextIOBase, encoding: str | None = None
) -> Generator[tuple[tokens._TokenType, str], None, None]:
    """Tokenize *sql* using the :class:`Lexer` and return a 2-tuple stream."""
    return Lexer.get_default_instance().get_tokens(sql, encoding)
