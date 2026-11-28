"""Utility functions."""

from __future__ import annotations

import itertools
import re
from collections import deque
from collections.abc import Callable, Generator, Iterator
from contextlib import contextmanager
from typing import Any, TypeVar

_T = TypeVar("_T")

_UNQUOTED_TEXT = re.compile(r"[^\r\n'\"]+")
_STRING_CONTENT = {
    '"': re.compile(r'(?:[^"\\]|\\.)*'),
    "'": re.compile(r"(?:[^'\\]|\\.)*"),
}


def split_unquoted_newlines(stmt: object) -> list[str]:
    """Split a string on all unquoted newlines."""
    text = str(stmt)
    length = len(text)
    lines: list[str] = []
    line_start = pos = 0
    unclosed_before = {'"': 0, "'": 0}
    while pos < length:
        char = text[pos]
        if char in "\r\n":
            lines.append(text[line_start:pos])
            pos += 2 if text.startswith("\r\n", pos) else 1
            line_start = pos
        elif char in unclosed_before:
            if pos >= unclosed_before[char]:
                m = _STRING_CONTENT[char].match(text, pos + 1)
                assert m is not None
                end = m.end()
                if end < length and text[end] == char:
                    pos = end + 1
                    continue
                unclosed_before[char] = end
            pos += 1
        else:
            m = _UNQUOTED_TEXT.match(text, pos)
            assert m is not None
            pos = m.end()
    lines.append(text[line_start:])
    return lines


def remove_quotes(val: str) -> str:
    """Helper that removes surrounding quotes from strings."""
    if not val:
        return val
    if val[0] in ('"', "'", "`") and val[0] == val[-1]:
        val = val[1:-1]
    return val


def recurse(*cls: type[object]) -> Callable[[Callable[..., _T]], Callable[..., _T]]:
    """Function decorator to apply a function recursively on token lists."""

    def wrap_func(f: Callable[..., _T]) -> Callable[..., _T]:
        def wrapped_func(tlist: object) -> None:
            for sgroup in tlist.get_sublists():  # type: ignore[attr-defined]
                if not isinstance(sgroup, cls):
                    wrapped_func(sgroup)
            f(tlist)

        return wrapped_func  # type: ignore[return-value]

    return wrap_func


def imt(
    token: Any,
    i: type[object] | tuple[type[object], ...] | None = None,
    m: tuple[Any, ...] | list[tuple[Any, ...]] | None = None,
    t: Any = None,
) -> bool:
    """Helper function to simplify comparisons with Token."""
    if token is None:
        return False

    if i and isinstance(token, i):
        return True

    if m:
        if isinstance(m, list):
            if any(token.match(*pattern) for pattern in m):
                return True
        elif token.match(*m):
            return True

    if t:
        if isinstance(t, list):
            if any(token.ttype in ttype for ttype in t):
                return True
        elif token.ttype in t:
            return True

    return False


def consume(iterator: Iterator[object], n: int | None) -> None:
    """Advance the iterator n-steps ahead. If n is none, consume entirely."""
    if n is None:
        deque(iterator, maxlen=0)
    else:
        next(itertools.islice(iterator, n, n), None)


@contextmanager
def offset(filter_: object, n: int = 0) -> Generator[None, None, None]:
    filter_.offset += n  # type: ignore[attr-defined]
    try:
        yield
    finally:
        filter_.offset -= n  # type: ignore[attr-defined]


@contextmanager
def indent(filter_: object, n: int = 1) -> Generator[None, None, None]:
    filter_.indent += n  # type: ignore[attr-defined]
    try:
        yield
    finally:
        filter_.indent -= n  # type: ignore[attr-defined]
