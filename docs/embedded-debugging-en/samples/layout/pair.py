"""Reference for short inputs and two-record arrays. Python 3.9+, no devices."""
import csv
import struct
import sys

LAYOUTS = {
    "natural": ("<B3xIH2x", (0, 4, 8)),
    "pack2": ("<BxIH", (0, 2, 6)),
    "packed": ("<BIH", (0, 1, 5)),
}
ONE = (1, 0x12345678, 1234)
TWO = (2, 0xAABBCCDD, 0x0ABC)
SOURCES = ("case", "layout", "order", "hex")
RESULTS = ("case", "layout", "order", "input_bytes", "batch_size", "tag2_off",
           "ticks2_off", "adc2_off", "tag1", "ticks1", "adc1", "tag2", "ticks2", "adc2")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def vectors():
    for name, (fmt, _) in LAYOUTS.items():
        # These are intentionally synthesized bytes, with zero padding.
        raw = struct.pack(fmt, *ONE) + struct.pack(fmt, *TWO)
        for order in ("little", "big"):
            for length in range(len(raw) + 1):
                yield "prefix-" + str(length), name, order, raw[:length]
    first, second = (struct.pack("<B3xIH2x", *r) for r in (ONE, TWO))
    displaced = first[:-2] + second
    yield "omit-first-tail", "natural", "little", displaced
    yield "zeros-at-end", "natural", "little", displaced + bytes(2)


def result(case, name, order, data):
    fmt, offsets = LAYOUTS[name]
    stride = struct.calcsize(fmt)
    second = [stride + x for x in offsets]
    values = []
    for offset, length in zip([*offsets, *second], [1, 4, 2] * 2):
        field = data[offset:offset + length]
        values.append(int.from_bytes(field, order) if len(field) == length else None)
    if case.startswith("prefix-") and order == "little":
        for n, pos in enumerate([*offsets, *second]):
            end = pos + (1, 4, 2)[n % 3]
            expect = (ONE + TWO)[n] if end <= len(data) else None
            require(values[n] == expect, f"{name} {case} field {n}")
    if case in ("omit-first-tail", "zeros-at-end"):
        require(tuple(values) == ONE + (0, 0x0ABCAABB, 0), "displaced record")
    return (case, name, order, len(data), 2 * stride, *second, *values)


if __name__ == "__main__":
    if sys.argv[1:] not in ([], ["--inputs"]):
        raise SystemExit("usage: python3 pair.py [--inputs]")
    inputs = len(sys.argv) == 2
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(SOURCES if inputs else RESULTS)
    cases = list(vectors())
    require(len(cases) == 116, "expected 114 prefixes and two displaced records")
    for case, name, order, data in cases:
        if inputs:
            writer.writerow((case, name, order, data.hex(" ").upper()))
        else:
            writer.writerow(result(case, name, order, data))
