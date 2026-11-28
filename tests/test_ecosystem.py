"""Ecosystem regression tests distilled from shadow integration (django-debug-toolbar, pgcli, mycli)."""

from __future__ import annotations

import psqlparse
from psqlparse import engine, exceptions, filters, sql


def test_django_debug_toolbar_aligned_indent_and_filter_stack() -> None:
    formatted = psqlparse.format(
        "SELECT id, name FROM users WHERE active = 1",
        keyword_case="upper",
        reindent_aligned=True,
    )
    assert "SELECT" in formatted
    assert "FROM" in formatted

    # AlignedIndentFilter with HTML char/newline (used by django-debug-toolbar)
    stack = engine.FilterStack()
    stack.enable_grouping()
    stack.stmtprocess.append(filters.AlignedIndentFilter(char="&nbsp;", n="<br/>"))
    stack.postprocess.append(filters.SerializerUnicode())
    html_out = "".join(stack.run("SELECT id, name FROM users WHERE active = 1"))
    assert "<br/>" in html_out

    # FilterStack._grouping = False fallback after SQLParseError
    deep_sql = "(" * 150 + "1" + ")" * 150
    fallback_stack = engine.FilterStack()
    fallback_stack.enable_grouping()
    try:
        _ = list(fallback_stack.run(deep_sql))
        raise AssertionError("Expected SQLParseError")
    except exceptions.SQLParseError:
        fallback_stack._grouping = False
        stmts = list(fallback_stack.run(deep_sql))
        assert len(stmts) == 1


def test_pgcli_mycli_dos_mutation_and_identifier_methods() -> None:
    orig_depth = engine.grouping.MAX_GROUPING_DEPTH
    orig_tokens = engine.grouping.MAX_GROUPING_TOKENS
    try:
        engine.grouping.MAX_GROUPING_DEPTH = None
        engine.grouping.MAX_GROUPING_TOKENS = None
        deep_sql = "(" * 150 + "1" + ")" * 150
        assert len(psqlparse.parse(deep_sql)) == 1
    finally:
        engine.grouping.MAX_GROUPING_DEPTH = orig_depth
        engine.grouping.MAX_GROUPING_TOKENS = orig_tokens

    # Identifier methods on schema.table AS alias and CTEs
    cte_sql = "WITH cte AS (SELECT u.id AS user_id FROM public.users AS u) SELECT c.user_id FROM cte c;"
    stmts = psqlparse.parse(cte_sql)
    assert len(stmts) == 1
    assert stmts[0].get_type() == "SELECT"

    stmt2 = psqlparse.parse("SELECT public.users.id AS uid FROM public.users u")[0]
    first_ident = next(t for t in stmt2.tokens if isinstance(t, sql.Identifier))
    assert first_ident.get_real_name() == "id"
    assert first_ident.get_parent_name() == "public"
    assert first_ident.get_alias() == "uid"

    # Dollar-quoted PL/pgSQL function splitting
    plpgsql = (
        "CREATE FUNCTION add_one(x int) RETURNS int AS $$ BEGIN RETURN x + 1; END; $$ LANGUAGE plpgsql; SELECT 42;"
    )
    assert len(psqlparse.split(plpgsql)) == 2
