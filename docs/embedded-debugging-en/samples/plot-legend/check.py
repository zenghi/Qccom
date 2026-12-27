"""Verify the bundled QCCOM waveform examples. Python 3.8+, no serial I/O.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent
FILES = {"rx": "all-rx.log", "tx": "middle-tx.log",
         "rb": "middle-rb.log", "sys": "middle-system.log", "prior": "with-history.log"}
TAG = {"rx": "RX", "tx": "TX", "rb": "RB", "sys": "##"}
HEADER = "time_s,channel,unit,value\n"


def records(case):
    if case == "prior":
        early = [(0, "RX", 1, 2), (1, "RX", 2, 2),
                 (2, "RX", 3, 9), (3, "RX", 4, 2)]
        return early + [(i+5, tag, x, y) for i, tag, x, y in records("rx")]
    return [(i, TAG[case] if i == 2 else "RX", 60 if i == 2 else 61, 61)
            for i in range(5)]


def logfile(case):
    return "".join(f"2026-11-18 09:00:0{i}.000 {d} x:{x},y:{y}\n"
                   for i, d, x, y in records(case))


def model(case, window, through, delay=0):
    """Ideal clock in seconds from the first row, inclusive at both ends."""
    left = max(0, records(case)[through-1][0] + delay / 1000 - window)
    taken = [(i, x, y) for i, d, x, y in records(case)[:through]
             if d in ("RX", "RB")]
    data = []
    varying = []
    for j, name in enumerate(("x", "y"), 1):
        if len({row[j] for row in taken}) > 1:
            varying.append(name)
        for row in taken:
            if row[0] >= left:
                data.append(f'{row[0] - left:g},"{name}","",{row[j]}\n')
    return varying, HEADER + "".join(data) if data else ""


def check():
    for key, name in FILES.items():
        if (ROOT / name).read_text(encoding="utf-8-sig") != logfile(key):
            raise SystemExit("Unexpected fixture: " + name)
    for key, span in (("rx", 5), ("tx", 5), ("rx", 1)):
        name = f"{key}-{span}s.csv"
        if (ROOT / name).read_text(encoding="utf-8-sig") != model(key, span, 5)[1]:
            raise SystemExit("Unexpected fixture: " + name)
    if (ROOT / "rx-late.csv").read_text(encoding="utf-8-sig") != model("rx", 1, 5, 125)[1]:
        raise SystemExit("Unexpected delayed snapshot")
    if model("rx", 1, 5, 1125)[1]:
        raise SystemExit("Expected an empty window")
    if model("prior", 4, 9)[1] != model("rx", 4, 5)[1]:
        raise SystemExit("Snapshot mismatch")
    for key in ("rx", "tx"):
        name = f"{key}-5s.qcap"
        cap = json.loads((ROOT / name).read_text(encoding="utf-8-sig"))
        rows = [r for r in records(key) if r[1] == "RX"]
        expected = [{"name": n, "unit": "", "points": [[r[0], r[j]] for r in rows]}
                    for j, n in ((2, "x"), (3, "y"))]
        if cap["channels"] != expected or cap["frames"] != len(rows):
            raise SystemExit("Unexpected capture: " + name)
    print("PASS 5 timed logs, 4 controlled-clock CSVs and 2 QCAP sessions")


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--case", choices=FILES, default="rx", help="direction on row 3")
    p.add_argument("--window", type=int, choices=(1, 2, 4, 5), default=5, help="seconds")
    p.add_argument("--through", type=int, choices=range(1, 10), help="last row")
    p.add_argument("--delay", type=int, choices=(0, 125, 1125), default=0, help="freeze delay in ms")
    group = p.add_mutually_exclusive_group()
    group.add_argument("--csv", action="store_true", help="print the model snapshot")
    group.add_argument("--check", action="store_true", help="verify bundled files")
    args = p.parse_args()
    if args.check:
        check()
        return
    size = len(records(args.case))
    if args.through is None:
        args.through = size
    if args.through > size:
        p.error("row exceeds length of this fixture")
    varying, table = model(args.case, args.window, args.through, args.delay)
    if args.csv:
        if not table:
            raise SystemExit("No data in this window")
        sys.stdout.buffer.write(table.encode("ascii"))
    else:
        print(FILES[args.case], "| rows processed", args.through, "| window", args.window, "s")
        print("Enabled by automatic legend:", ", ".join(varying) or "none")
        print("Snapshot data rows:", max(0, len(table.splitlines()) - 1))
        print(table, end="")


if __name__ == "__main__":
    main()
