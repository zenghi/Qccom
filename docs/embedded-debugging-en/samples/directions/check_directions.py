"""Build four synthetic QCCOM records and inspect direction tags after import.

Python 3.9+, no device, network or dependencies. This is a model for the
fixtures below, not a general log parser. Each import starts in an empty view.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
import itertools
from pathlib import Path

MODES = ("dated", "plain", "chars", "marks", "codes", "ascii")
BODIES = {"hit": "ADDR=abc", "idle": "idle"}
STAMP = "2026-12-27 08:01:02.003 "
TIME = "08:01:02.003  "
CODES = ("RX ", "RB ", "TX ", "## ")
MARKS = ("", "B › ", "TX › ", "◆ ")


def sample(mode, body):
    starts = {
        "dated": [STAMP + x for x in CODES],
        "plain": [""] * 4,
        "chars": [TIME + x for x in MARKS],
        "marks": MARKS,
        "codes": CODES,
        "ascii": [x.replace("›", ">") for x in MARKS],
    }
    suffix = "" if mode in ("chars", "marks") else "\n"
    return ("\n".join(x + BODIES[body] for x in starts[mode]) + suffix).encode("utf-8")


def parse(row):
    # Restrict the recognized dates and times to the two literal fixtures.
    if row.startswith(STAMP):
        rest = row[len(STAMP):]
        for code, kind in zip(CODES, "ABTS"):
            if rest.startswith(code):
                return kind, rest[len(code):]
        return "A", rest
    rest = row.removeprefix(TIME)
    for mark, kind in zip(MARKS[1:], "BTS"):
        if rest.startswith(mark):
            return kind, rest[len(mark):]
    return "A", rest


def inspect(raw, tx):
    records = []
    for row in raw.decode("utf-8").splitlines():
        direction, text = parse(row)
        counted = direction == "A" and "ADDR=" in text
        visible = counted if direction == "A" else (direction != "T" or tx == "show")
        records.append((direction, text, int(counted), int(visible)))
    return records


def summary(mode, body, tx):
    raw = sample(mode, body)
    rows = inspect(raw, tx)
    return [mode, body, tx, len(raw), "".join(r[0] for r in rows),
            sum(r[2] for r in rows), sum(r[3] for r in rows) + 1,
            "".join(str(r[3]) for r in rows)]


def verify():
    here = Path(__file__).resolve().parent
    with (here / "results.tsv").open(encoding="utf-8", newline="") as f:
        table = list(csv.reader(f, delimiter="\t"))
    expected = [list(map(str, summary(m, b, t))) for m, b, t in
                itertools.product(MODES, BODIES, ("show", "hide"))]
    if table[1:] != expected:
        raise ValueError("Unexpected result in results.tsv")
    for mode in MODES:
        if (here / (mode + ".log")).read_bytes() != sample(mode, "hit"):
            raise ValueError("Sample bytes changed for " + mode)
    print("PASS 24 views and 6 UTF-8 fixtures")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--mode", choices=MODES, default="dated")
    p.add_argument("--body", choices=BODIES, default="hit")
    p.add_argument("--tx", choices=("show", "hide"), default="show")
    p.add_argument("--check", action="store_true")
    p.add_argument("--save", type=Path, help="create a new .log file without overwriting")
    args = p.parse_args()
    if args.check:
        verify()
    raw = sample(args.mode, args.body)
    print("dir\ttext\tcounted\tvisible")
    for record in inspect(raw, args.tx):
        print(*record, sep="\t")
    row = summary(args.mode, args.body, args.tx)
    print("bytes=%d dirs=%s badge=%d visible_with_status=%d" % tuple(row[3:7]))
    if args.save:
        with args.save.open("xb") as f:
            f.write(raw)


if __name__ == "__main__":
    main()
