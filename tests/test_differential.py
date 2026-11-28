"""Layer 1: Differential property-based fuzzing against sqlparse 0.6.1."""

from __future__ import annotations

import psqlparse
import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

sqlparse = pytest.importorskip("sqlparse")

SQL_FRAGMENTS = st.sampled_from(
    [
        "SELECT",
        "select",
        "FROM",
        "WHERE",
        "INSERT INTO",
        "UPDATE",
        "DELETE FROM",
        "CREATE OR REPLACE",
        "LEFT OUTER JOIN",
        "GROUP BY",
        "ORDER BY",
        "UNION ALL",
        "END IF",
        "END LOOP",
        "BEGIN",
        "END",
        "CASE",
        "WHEN",
        "THEN",
        "ELSE",
        "AS",
        "IN",
        "NOT NULL",
        "ASC NULLS FIRST",
        "DESC NULLS LAST",
        "DOUBLE PRECISION",
        "IF NOT EXISTS",
        "PRIMARY KEY",
        "HANDLER FOR",
        "GO",
        "GO 2",
        "a",
        "b_1",
        "t",
        "users",
        "`col`",
        "`a``b`",
        "[col]",
        '"col"',
        '"a""b"',
        '"a\\"b"',
        "123",
        "-42",
        "3.14",
        ".5",
        "1.",
        "1.5e-3",
        "0xFF",
        "'hello'",
        "'it''s'",
        "'a\\'b'",
        "$$dollar$$",
        "$$$$",
        "$tag$body$tag$",
        "/* comment */",
        "/*+ HINT(a) */",
        "-- line comment\n",
        "# mysql comment\n",
        "--+ hint\n",
        ";",
        ",",
        ".",
        "(",
        ")",
        "::",
        ":=",
        "*",
        "=",
        "<>",
        "!=",
        "<=",
        ">=",
        "->>",
        "#>>",
        "@>",
        "<@",
        "?|",
        "?&",
        "?",
        "%s",
        "%(name)s",
        ":id",
        "$1",
        " ",
        "  ",
        "\t",
        "\n",
        "\r\n",
        "café",
        "'🚀'",
        "AT TIME ZONE 'UTC'",
        "NOT LIKE",
        "ILIKE",
        "REGEXP BINARY",
        "\\dt",
        "@var",
        "##temp",
    ]
)

SQL_DOCS = st.lists(SQL_FRAGMENTS, min_size=0, max_size=30).map("".join)


@given(sql=SQL_DOCS)
@settings(max_examples=200, deadline=None)
def test_differential_tokenize(sql: str) -> None:
    got = [(repr(t), v) for t, v in psqlparse.lexer.tokenize(sql)]
    exp = [(repr(t), v) for t, v in sqlparse.lexer.tokenize(sql)]
    assert got == exp


@given(sql=SQL_DOCS, strip_semi=st.booleans())
@settings(max_examples=200, deadline=None)
def test_differential_split(sql: str, strip_semi: bool) -> None:
    assert psqlparse.split(sql, strip_semicolon=strip_semi) == sqlparse.split(sql, strip_semicolon=strip_semi)


@given(sql=SQL_DOCS)
@settings(max_examples=150, deadline=None)
def test_differential_parse_and_format(sql: str) -> None:
    got_parse = [str(s) for s in psqlparse.parse(sql)]
    exp_parse = [str(s) for s in sqlparse.parse(sql)]
    assert got_parse == exp_parse

    got_fmt = psqlparse.format(sql, keyword_case="upper", reindent=True)
    exp_fmt = sqlparse.format(sql, keyword_case="upper", reindent=True)
    assert got_fmt == exp_fmt


@given(
    raw=st.text(
        alphabet=st.characters(
            max_codepoint=0x05FF,
            whitelist_categories=("Ll", "Lu", "Zs", "Po", "Ps", "Pe", "Pd", "Sm"),
        ),
        max_size=120,
    )
)
@settings(max_examples=200, deadline=None)
def test_differential_arbitrary_unicode(raw: str) -> None:
    got = [(repr(t), v) for t, v in psqlparse.lexer.tokenize(raw)]
    exp = [(repr(t), v) for t, v in sqlparse.lexer.tokenize(raw)]
    assert got == exp
    assert psqlparse.split(raw) == sqlparse.split(raw)


@given(raw=st.text(alphabet=st.characters(blacklist_categories=("Cs",)), max_size=120))
@settings(max_examples=100, deadline=None)
def test_arbitrary_unicode_no_crash(raw: str) -> None:
    toks = list(psqlparse.lexer.tokenize(raw))
    assert "".join(v for _, v in toks) == raw
    _ = psqlparse.split(raw)
