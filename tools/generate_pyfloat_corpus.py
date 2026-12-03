"""Regenerate tests/fixtures/pyfloat.json: Python float reprs the Rust formatter must match.

Run against the Python reference environment:

    uv run python tools/generate_pyfloat_corpus.py

The corpus mixes hand-picked boundary values with a deterministic pseudo-random sample
across the exponent range, so `format_py_float` is checked against Python rather than
against Rust's own float formatting (which differs at halfway cases).
"""

from __future__ import annotations

import json
import pathlib
import random
import struct

OUT = pathlib.Path(__file__).resolve().parent.parent / "tests" / "fixtures" / "pyfloat.json"

HAND_PICKED = [
    0.0, -0.0, 1.0, -1.0, 1.5, 2.7, 0.1, 0.1 + 0.2, 1 / 3, 100.0, -2.5,
    1e-7, 1e-9, 1.5e-9, 1e-4, 1e-5, 1e-6, 1e15, 1e16, 1e17, 1e16 - 2.0,
    123456789.123456, 1234567890123456.0, 12345678901234567.0,
    5e-324, 1.7976931348623157e308, 0.0001234, 1234.5678, 999999999999999.9,
    -0.0000001, 3.141592653589793, 1e-323, 2.2250738585072014e-308,
    # Halfway cases where Rust's shortest formatting differs from Python's.
    1000000000000000.25, 100000000000000.125, 9007199254740993.0,
    2.5, 3.5, 0.5, 1.5, 1234567890123456.5,
    # Adjacent to the decimal/scientific threshold (decimal exponent 16).
    9999999999999998.0, 1.0000000000000002e16, 99999999999999990.0,
]


def random_values(count: int) -> list[float]:
    rng = random.Random(2026)
    values = []
    while len(values) < count:
        bits = rng.getrandbits(64)
        value = struct.unpack("<d", struct.pack("<Q", bits))[0]
        if value != value or value in (float("inf"), float("-inf")):
            continue
        values.append(value)
    return values


def main() -> None:
    values = HAND_PICKED + random_values(300)
    entries = []
    for value in values:
        bits = int.from_bytes(struct.pack("<d", value), "little")
        entries.append({"f64_bits": bits, "f64": value, "py_repr": repr(value)})
    OUT.write_text(json.dumps({"values": entries}, indent=2), encoding="utf-8")
    print(f"wrote {len(entries)} values to {OUT}")


if __name__ == "__main__":
    main()
