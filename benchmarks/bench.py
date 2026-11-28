"""Benchmark psqlparse vs sqlparse on realistic SQL workloads."""

from __future__ import annotations

import statistics
import time

import psqlparse

try:
    import sqlparse
except ImportError:
    sqlparse = None  # type: ignore[assignment]

SIMPLE_SQL = (
    "SELECT u.id, u.email, o.total FROM users u "
    "INNER JOIN orders o ON u.id = o.user_id "
    "WHERE o.status = 'paid' AND o.total >= 100.50 "
    "ORDER BY o.created_at DESC LIMIT 50;"
)

BATCH_SQL = "\n".join(
    f"SELECT id, name, 'val_{i}' FROM tbl_{i % 10} WHERE active = 1 AND score > {i * 1.5};" for i in range(200)
)

ADVERSARIAL_DOLLAR = "$tag$ " * 2000 + "SELECT 1;"


def bench(fn, iters: int) -> float:  # type: ignore[no-untyped-def]
    for _ in range(5):
        fn()
    times = []
    for _ in range(5):
        t0 = time.perf_counter()
        for _ in range(iters):
            fn()
        times.append((time.perf_counter() - t0) / iters * 1e6)
    return statistics.median(times)


def main() -> None:
    workloads = [
        (
            "tokenize(simple)",
            lambda: list(psqlparse.lexer.tokenize(SIMPLE_SQL)),
            lambda: list(sqlparse.lexer.tokenize(SIMPLE_SQL)),
            2000,
        ),
        ("split(simple)", lambda: psqlparse.split(SIMPLE_SQL), lambda: sqlparse.split(SIMPLE_SQL), 2000),
        ("split(200_stmts)", lambda: psqlparse.split(BATCH_SQL), lambda: sqlparse.split(BATCH_SQL), 50),
        ("parse(simple)", lambda: psqlparse.parse(SIMPLE_SQL), lambda: sqlparse.parse(SIMPLE_SQL), 500),
        (
            "format(simple)",
            lambda: psqlparse.format(SIMPLE_SQL, keyword_case="upper", reindent=True),
            lambda: sqlparse.format(SIMPLE_SQL, keyword_case="upper", reindent=True),
            500,
        ),
        (
            "tokenize(200_stmts)",
            lambda: list(psqlparse.lexer.tokenize(BATCH_SQL)),
            lambda: list(sqlparse.lexer.tokenize(BATCH_SQL)),
            50,
        ),
    ]
    for name, fn_new, fn_old, iters in workloads:
        us_new = bench(fn_new, iters)
        if sqlparse is not None:
            us_old = bench(fn_old, iters)
            print(f"{name:22s}: psqlparse={us_new:8.2f} us  sqlparse={us_old:9.2f} us  speedup={us_old / us_new:6.2f}x")
        else:
            print(f"{name:22s}: psqlparse={us_new:8.2f} us")


if __name__ == "__main__":
    main()
