"""Tokens."""

from __future__ import annotations

from typing import Any


class _TokenType(tuple[str, ...]):
    parent: _TokenType | None = None
    _is_keyword: bool
    _is_whitespace: bool
    _is_newline: bool

    def __new__(cls, items: tuple[str, ...] = ()) -> _TokenType:
        obj = super().__new__(cls, items)
        obj._is_keyword = len(items) >= 1 and items[0] == "Keyword"
        obj._is_whitespace = len(items) >= 2 and items[0] == "Text" and items[1] == "Whitespace"
        obj._is_newline = len(items) >= 3 and items[0] == "Text" and items[1] == "Whitespace" and items[2] == "Newline"
        return obj

    def __contains__(self, item: object) -> bool:
        return item is not None and (self is item or (isinstance(item, tuple) and item[: len(self)] == self))

    def __getattr__(self, name: str) -> _TokenType:
        if name.startswith("__"):
            raise AttributeError(name)
        new = _TokenType(self + (name,))
        setattr(self, name, new)
        new.parent = self
        return new

    def __repr__(self) -> str:
        return "Token" + ("." if self else "") + ".".join(self)


Token: Any = _TokenType()

# Special token types
Text: _TokenType = Token.Text
Whitespace: _TokenType = Text.Whitespace
Newline: _TokenType = Whitespace.Newline
Error: _TokenType = Token.Error
Other: _TokenType = Token.Other

# Common token types for source code
Keyword: _TokenType = Token.Keyword
Name: _TokenType = Token.Name
Literal: _TokenType = Token.Literal
String: _TokenType = Literal.String
Number: _TokenType = Literal.Number
Punctuation: _TokenType = Token.Punctuation
Operator: _TokenType = Token.Operator
Comparison: _TokenType = Operator.Comparison
Wildcard: _TokenType = Token.Wildcard
Comment: _TokenType = Token.Comment
Assignment: _TokenType = Token.Assignment

# Generic types for non-source code
Generic: _TokenType = Token.Generic
Command: _TokenType = Generic.Command

# String and some others are not direct children of Token.
Token.Token = Token
Token.String = String
Token.Number = Number

# SQL specific tokens
DML: _TokenType = Keyword.DML
DDL: _TokenType = Keyword.DDL
CTE: _TokenType = Keyword.CTE
