from collections.abc import Generator
from typing import IO, Any

from psqlparse import cli, engine, exceptions, filters, formatter, keywords, lexer, sql, tokens, utils

__version__: str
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
) -> tuple[sql.Statement, ...]: ...
def parsestream(
    stream: str | bytes | bytearray | IO[str],
    encoding: str | None = None,
) -> Generator[sql.Statement]: ...
def format(
    sql: str | bytes | bytearray | IO[str],
    encoding: str | None = None,
    **options: Any,
) -> str: ...
def split(
    sql: str | bytes | bytearray | IO[str],
    encoding: str | None = None,
    strip_semicolon: bool = False,
) -> list[str]: ...
