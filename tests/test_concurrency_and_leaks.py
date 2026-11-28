"""Layer 4: 8-thread concurrency hammer and tracemalloc leak check (20k+ iters)."""

from __future__ import annotations

import tracemalloc
from concurrent.futures import ThreadPoolExecutor

import psqlparse

SAMPLE_SQL = (
    "/*+ HINT */ SELECT u.id, u.name, 'café' FROM users u "
    "LEFT OUTER JOIN orders o ON u.id = o.user_id "
    "WHERE o.total >= 100.50 AND u.tag = $$ok$$; "
    "DELETE FROM logs WHERE created_at < '2025-01-01';"
)


def test_8_thread_concurrency() -> None:
    def worker(idx: int) -> int:
        total = 0
        for _ in range(200):
            toks = list(psqlparse.lexer.tokenize(SAMPLE_SQL))
            stmts = psqlparse.split(SAMPLE_SQL)
            parsed = psqlparse.parse(SAMPLE_SQL)
            formatted = psqlparse.format(SAMPLE_SQL, keyword_case="upper")
            assert len(stmts) == 2
            assert len(parsed) == 2
            assert "SELECT" in formatted
            total += len(toks) + idx
        return total

    with ThreadPoolExecutor(max_workers=8) as pool:
        results = list(pool.map(worker, range(8)))
    assert len(results) == 8


def test_tracemalloc_no_leak_20k_iters() -> None:
    # Warmup
    for _ in range(500):
        _ = psqlparse.split(SAMPLE_SQL)
        _ = list(psqlparse.lexer.tokenize(SAMPLE_SQL))

    tracemalloc.start()
    snap1 = tracemalloc.take_snapshot()
    for _ in range(20_000):
        _ = psqlparse.split(SAMPLE_SQL)
        _ = list(psqlparse.lexer.tokenize(SAMPLE_SQL))
    snap2 = tracemalloc.take_snapshot()
    tracemalloc.stop()

    diff_bytes = sum(stat.size_diff for stat in snap2.compare_to(snap1, "lineno"))
    # Allow small Python GC/interning jitter, must be well under 2 MiB for 20k iters
    assert diff_bytes < 2 * 1024 * 1024, f"Memory grew by {diff_bytes} bytes"
