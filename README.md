# psqlparse-rs

[![CI](https://github.com/gatewaytofredom/psqlparse-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/gatewaytofredom/psqlparse-rs/actions/workflows/ci.yml)
[![PyPI](https://img.shields.io/pypi/v/psqlparse-rs.svg)](https://pypi.org/project/psqlparse-rs/)
[![Python Versions](https://img.shields.io/pypi/pyversions/psqlparse-rs.svg)](https://pypi.org/project/psqlparse-rs/)
[![License: BSD-3-Clause](https://img.shields.io/badge/License-BSD--3--Clause-blue.svg)](https://github.com/gatewaytofredom/psqlparse-rs/blob/main/LICENSE)

A fast, drop-in replacement for [`sqlparse`](https://pypi.org/project/sqlparse/) to tokenize, split, parse, and format SQL in Python — up to **97x faster** on statement splitting and **25x faster** on lexing.

## Install

```bash
pip install psqlparse-rs
```

Prebuilt wheels are included for Linux, macOS, and Windows (Python 3.9+, no Rust toolchain needed).

## Usage

```python
import psqlparse

# Split a multi-statement SQL script
statements = psqlparse.split("SELECT 1; SELECT 2;")

# Format SQL with familiar sqlparse options
pretty = psqlparse.format("select a, b from users where id = 1", keyword_case="upper", reindent=True)

# Parse into a statement tree
parsed = psqlparse.parse("SELECT id, name FROM users WHERE active = true")
```

`psqlparse` mirrors the `sqlparse` API (`parse`, `parsestream`, `split`, `format`, `tokens`, `sql`, `engine`, `filters`, `formatter`, `exceptions`) and accepts `str`, `bytes`, `bytearray`, or file-like streams.

## Performance

Measured against `sqlparse` 0.6.1 (`benchmarks/bench.py`):

| Workload | `sqlparse` (x86-64) | `psqlparse` (x86-64) | `sqlparse` (Apple M4) | `psqlparse` (Apple M4) |
|---|---:|---:|---:|---:|
| `split` (simple) | 266.21 µs | **2.74 µs** (97.1x) | 189.65 µs | **2.33 µs** (81.5x) |
| `split` (200 statements) | 24,106.30 µs | **314.64 µs** (76.6x) | 17,675.32 µs | **212.17 µs** (83.3x) |
| `tokenize` (simple) | 152.38 µs | **6.16 µs** (24.8x) | 133.18 µs | **5.21 µs** (25.6x) |
| `tokenize` (200 statements) | 16,515.92 µs | **878.75 µs** (18.8x) | 13,127.40 µs | **761.33 µs** (17.2x) |
| `parse` (simple) | 864.84 µs | **361.59 µs** (2.4x) | 562.30 µs | **226.41 µs** (2.5x) |
| `format` (simple) | 1,042.42 µs | **540.91 µs** (1.9x) | 689.53 µs | **338.25 µs** (2.0x) |

## Under the hood

- Written in Rust (PyO3) with zero external runtime dependencies and runtime SIMD dispatch (AVX2 / SSE2 / ARM64 NEON)
- Compact `cp39-abi3` wheel (`gil_used = false`, free-threaded Python ready) with PEP 561 type stubs (`py.typed` + `.pyi` stubs)

## License

BSD-3-Clause
