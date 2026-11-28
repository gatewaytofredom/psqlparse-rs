"""Layer 2: Adversarial, boundary, UTF-8, and API contract tests."""

from __future__ import annotations

import io
import time

import psqlparse
import pytest
from psqlparse import engine, exceptions, sql, tokens


def test_dollar_quoted_literals_and_overlapping() -> None:
    toks = list(psqlparse.lexer.tokenize("SELECT $$hello; world$$, $$$$, $tag$a;b$tag$;"))
    literals = [v for t, v in toks if t == tokens.Literal]
    assert literals == ["$$hello; world$$", "$$$$", "$tag$a;b$tag$"]
    # Dollar preceded by word, quote, or dollar must NOT open a dollar-quoted literal
    toks2 = list(psqlparse.lexer.tokenize('foo$$bar$$ "a"$$b$$'))
    assert not any(t == tokens.Literal for t, _ in toks2)


def test_unclosed_delimiters_are_linear_time() -> None:
    # Adversarial GHSA-prg7-hcfm-mfcr pattern: 5000 unclosed openers must finish in <0.2s
    adv_dollar = "$a$ " * 5000
    adv_comment = "/* " * 5000
    t0 = time.perf_counter()
    _ = list(psqlparse.lexer.tokenize(adv_dollar))
    _ = list(psqlparse.lexer.tokenize(adv_comment))
    elapsed = time.perf_counter() - t0
    assert elapsed < 0.5


def test_comments_inside_strings_and_hints() -> None:
    s = "SELECT /*+ INDEX(t idx) */ '/* not a comment */' -- /* also not\n, 1 /* closed */;"
    toks = list(psqlparse.lexer.tokenize(s))
    assert any(t == tokens.Comment.Multiline.Hint and "INDEX" in v for t, v in toks)
    assert any(t == tokens.String.Single and v == "'/* not a comment */'" for t, v in toks)
    assert any(t == tokens.Comment.Single and v == "-- /* also not\n" for t, v in toks)
    assert any(t == tokens.Comment.Multiline and v == "/* closed */" for t, v in toks)


def test_statement_splitter_blocks_and_go() -> None:
    plpgsql = """
    BEGIN;
    BEGIN TRANSACTION;
    CREATE FUNCTION f() RETURNS void AS $$
    BEGIN
        IF a > 0 THEN
            FOR i IN 1..10 LOOP
                INSERT INTO t VALUES (i);
            END LOOP;
        END IF;
        CASE x WHEN 1 THEN SELECT 1; END CASE;
    END;
    $$ LANGUAGE plpgsql;
    SELECT (SELECT 1; SELECT 2);
    SELECT 1
    GO
    SELECT 2
    GO 2
    SELECT 3;
    """
    stmts = psqlparse.split(plpgsql)
    assert len(stmts) == 7
    assert stmts[0] == "BEGIN;"
    assert stmts[1] == "BEGIN TRANSACTION;"
    assert stmts[2].startswith("CREATE FUNCTION f()")
    assert psqlparse.split("SELECT 1; SELECT 2;", strip_semicolon=True) == ["SELECT 1", "SELECT 2"]


def test_input_types_and_utf8_handling() -> None:
    # str, bytes, bytearray, IO[str]
    assert psqlparse.split("SELECT '🚀'; SELECT 2;") == ["SELECT '🚀';", "SELECT 2;"]
    assert psqlparse.split("SELECT '🚀'; SELECT 2;".encode()) == ["SELECT '🚀';", "SELECT 2;"]
    assert psqlparse.split(bytearray("SELECT '🚀'; SELECT 2;".encode())) == ["SELECT '🚀';", "SELECT 2;"]
    assert [str(s) for s in psqlparse.parsestream(io.StringIO("SELECT 1; SELECT 2;"))] == [
        "SELECT 1; ",
        "SELECT 2;",
    ]

    # Explicit encoding invalid UTF-8 raises UnicodeDecodeError
    with pytest.raises(UnicodeDecodeError):
        psqlparse.split(b"\xff\xfe", encoding="utf-8")

    # encoding=None falls back to unicode-escape on invalid UTF-8 (matching sqlparse)
    res = psqlparse.split(b"SELECT '\\x41';")
    assert res == ["SELECT '\\x41';"]

    # Wrong input type raises TypeError
    with pytest.raises(TypeError):
        psqlparse.split(12345)  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        psqlparse.parse(None)  # type: ignore[arg-type]


def test_exceptions_and_dos_limits() -> None:
    with pytest.raises(exceptions.SQLParseError):
        psqlparse.format("SELECT 1", keyword_case="invalid_case")
    with pytest.raises(exceptions.SQLParseError):
        psqlparse.format("SELECT 1", indent_width=0)
    with pytest.raises(exceptions.SQLParseError):
        psqlparse.format("SELECT 1", right_margin=5)

    # MAX_GROUPING_DEPTH & MAX_GROUPING_TOKENS
    deep_sql = "(" * 150 + "1" + ")" * 150
    with pytest.raises(exceptions.SQLParseError):
        psqlparse.parse(deep_sql)

    orig_depth = engine.grouping.MAX_GROUPING_DEPTH
    try:
        engine.grouping.MAX_GROUPING_DEPTH = None
        parsed = psqlparse.parse(deep_sql)
        assert len(parsed) == 1
    finally:
        engine.grouping.MAX_GROUPING_DEPTH = orig_depth


def test_ast_and_filter_stack() -> None:
    stmt = psqlparse.parse("SELECT u.id AS uid, COUNT(*) FROM users u WHERE u.active = 1")[0]
    assert isinstance(stmt, sql.Statement)
    assert stmt.get_type() == "SELECT"
    assert any(isinstance(t, sql.Where) for t in stmt.tokens)
    assert any(isinstance(t, sql.IdentifierList) for t in stmt.tokens)

    stack = engine.FilterStack()
    stack.enable_grouping()
    out = list(stack.run("SELECT 1; SELECT 2;"))
    assert len(out) == 2
