"""Parse SQL statements."""

from __future__ import annotations

from collections.abc import Generator
from typing import IO, Any

from psqlparse import _psqlparse, cli, engine, exceptions, filters, formatter, keywords, lexer, sql, tokens, utils

__version__ = "0.1.0"
__all__ = [
    "cli",
    "engine",
    "exceptions",
    "filters",
    "format",
    "formatter",
    "keywords",
    "lexer",
    "parse",
    "parsestream",
    "split",
    "sql",
    "tokens",
    "utils",
]


def parse(
    sql: str | bytes | bytearray | IO[str],
    encoding: str | None = None,
) -> tuple[sql.Statement, ...]:
    """Parse sql and return a tuple of statements."""
    return tuple(parsestream(sql, encoding))


def parsestream(
    stream: str | bytes | bytearray | IO[str],
    encoding: str | None = None,
) -> Generator[sql.Statement, None, None]:
    """Parses sql statements from a string, bytes, bytearray, or file-like object."""
    stack = engine.FilterStack()
    stack.enable_grouping()
    return stack.run(stream, encoding)


def format(
    sql: str | bytes | bytearray | IO[str],
    encoding: str | None = None,
    **options: Any,
) -> str:
    """Format *sql* according to *options*."""
    stack = engine.FilterStack()
    options = formatter.validate_options(options)
    stack = formatter.build_filter_stack(stack, options)
    stack.postprocess.append(filters.SerializerUnicode())
    return "".join(stack.run(sql, encoding))


def split(
    sql: str | bytes | bytearray | IO[str],
    encoding: str | None = None,
    strip_semicolon: bool = False,
) -> list[str]:
    """Split *sql* into single statements."""
    if isinstance(sql, (str, bytes, bytearray)):
        return _psqlparse.split_fast(sql, encoding, strip_semicolon)
    stack = engine.FilterStack(strip_semicolon=strip_semicolon)
    return [str(stmt).strip() for stmt in stack.run(sql, encoding)]
