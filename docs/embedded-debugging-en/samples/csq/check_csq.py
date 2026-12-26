#!/usr/bin/env python3
"""Compare two QCCOM line checks on the six supplied RX examples (Python 3.8+).

No serial, network, device or model access. This is an independent teaching
model for the bundled ASCII samples. Each prefix is a new snapshot at one
poll, with a confirmed write, before timeout and without any MQTT check.
"""

import argparse
from pathlib import Path

DATA = Path(__file__).with_name("csq.hex.txt")
RULES = {"prefix": (b"+CSQ: *",), "pair": (b"+CSQ: 27,99", b"OK")}


def fixtures(path=DATA):
    rows = {}
    for line in path.read_text(encoding="ascii").splitlines():
        key, hex_bytes = line.split(maxsplit=1)
        if key in rows:
            raise ValueError("duplicate sample name")
        rows[key] = bytes.fromhex(hex_bytes)
    if list(rows) != list("ABCDEF") or any(not data for data in rows.values()):
        raise ValueError("expected six nonempty samples A through F")
    return rows


def lines(data):
    start = 0
    while start < len(data):
        lf = data.find(b"\n", start)
        stop = len(data) if lf < 0 else lf
        text = data[start:stop]
        if text.endswith(b"\r"):
            text = text[:-1]
        yield start, text, lf >= 0
        start = stop + 1


def evaluate(data, rule="prefix", live=False):
    """Return a status string and zero-based match offsets on success."""
    if not 1 <= len(data) <= 65536:
        raise ValueError("select 1 to 65536 bytes")
    rows = list(lines(data))
    if any(s == b"ERROR" for _, s, _ in rows):
        # ERROR is the only device error used in this sample set.
        return "device_error", []
    if live:
        boundary = next((i for i, (_, s, lf) in enumerate(rows) if lf and s == b"OK"), None)
        if boundary is None:
            return "wait", []
        rows = rows[:boundary + 1]
    want = RULES[rule]
    offsets = []
    for offset, text, _ in rows:
        pattern = want[len(offsets)]
        if pattern.endswith(b"*"):
            match = text.startswith(pattern[:-1]) and len(text) > len(pattern) - 1
        else:
            match = text == pattern
        if match:
            offsets.append(offset)
            if len(offsets) == len(want):
                return "pass", offsets
    return "miss%d" % (len(offsets) + 1), []


def cell(result):
    status, hits = result
    return str(hits) if status == "pass" else status


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", nargs="?", choices=list("ABCDEF"), help="one sample, default all")
    parser.add_argument("--bytes", type=int, help="only the first N bytes of a single sample")
    args = parser.parse_args()
    cases = fixtures()
    if args.bytes is not None and (not args.case or not 1 <= args.bytes <= len(cases[args.case])):
        parser.error("choose one sample and a length within it")
    print("case | bytes | offline default | offline two lines | live logic default | live logic two lines")
    for key, original in cases.items():
        if args.case and args.case != key:
            continue
        sample = original[:args.bytes]
        results = [cell(evaluate(sample, rule, live)) for live in (False, True) for rule in RULES]
        print(" | ".join([key, str(len(sample))] + results))


if __name__ == "__main__":
    main()
