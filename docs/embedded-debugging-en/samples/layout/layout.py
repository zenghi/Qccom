"""Offline fixed-layout examples. Standard library, Python 3.9+."""
import csv
import struct
import sys
from pathlib import Path

LAYOUTS = {
    "natural": ("B3xIH2x", (0, 4, 8)),
    "pack2": ("BxIH", (0, 2, 6)),
    "packed": ("BIH", (0, 1, 5)),
}
HEADER = ("case", "layout", "order", "input_bytes", "sizeof", "extra_minus_short",
          "tag_off", "ticks_off", "adc_off", "tag", "ticks", "adc")


def require(condition, label):
    if not condition:
        raise ValueError(label)


def main():
    with Path(__file__).with_name("samples.csv").open(encoding="ascii", newline="") as f:
        vectors = [(r["case"], bytes.fromhex(r["hex"])) for r in csv.DictReader(f)]
    require([k for k, _ in vectors] == list("ABCDEF"), "expected cases A through F")
    results = {}
    rows = []
    for case, raw in vectors:
        for name, (pattern, offsets) in LAYOUTS.items():
            for order, prefix in (("little", "<"), ("big", ">")):
                model = struct.Struct(prefix + pattern)
                values = tuple(int.from_bytes(raw[start:start + n], order)
                               if start + n <= len(raw) else None
                               for start, n in zip(offsets, (1, 4, 2)))
                if len(raw) >= model.size:
                    require(model.unpack_from(raw) == values, "explicit struct layout")
                results[case, name, order] = values
                rows.append((case, name, order, len(raw), model.size, len(raw) - model.size,
                             *offsets, *values))
    good = (1, 0x12345678, 1234)
    for name, cases in (("natural", "ABE"), ("packed", "CF"), ("pack2", "D")):
        for case in cases:
            require(results[case, name, "little"] == good, case)
    require(results["A", "packed", "little"] == (1, 0x78000000, 13398), "misaligned")
    require(results["A", "natural", "big"] == (1, 0x78563412, 0xD204), "byte order")
    require(results["C", "natural", "little"] == (1, None, None), "short fields")
    require(results["F", "natural", "little"] != good, "size alone is insufficient")
    require(struct.pack("<BIH", *good) == dict(vectors)["C"], "seven-byte encoding")
    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow(HEADER)
    out.writerows(rows)


if __name__ == "__main__":
    main()
