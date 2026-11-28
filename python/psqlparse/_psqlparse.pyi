"""Native Rust/SIMD extension module stubs."""

__all__ = ["split_fast", "tokenize_raw"]

def tokenize_raw(sql: str | bytes | bytearray, encoding: str | None = None) -> list[tuple[int, str]]: ...
def split_fast(
    sql: str | bytes | bytearray, encoding: str | None = None, strip_semicolon: bool = False
) -> list[str]: ...
