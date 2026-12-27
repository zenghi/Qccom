"""Inspect bus.vcd, a fixed two-channel, 1 ns example. Python 3.9+."""
import argparse
from collections import Counter
from itertools import product
from pathlib import Path

HERE = Path(__file__).resolve().parent


def read_sample():
    rows = (HERE / "bus.vcd").read_text(encoding="ascii").splitlines()
    header = ["$timescale 1 ns $end", "$scope module testbench $end",
              "$var wire 1 ! line $end", '$var wire 4 " data [3:0] $end',
              "$upscope $end", "$enddefinitions $end"]
    if rows[:6] != header or rows[-1:] != ["#50"]:
        raise ValueError("Expected the bus.vcd fixture")
    traces = {"line": [], "data": []}
    tick = None
    for row in rows[6:]:
        if row.startswith("#"):
            tick = int(row[1:])
        elif row.endswith("!"):
            traces["line"].append((tick, row[:-1]))
        elif row.startswith("b") and row.endswith(' "'):
            traces["data"].append((tick, row[1:-2]))
        elif row not in ("$dumpvars", "$end"):
            raise ValueError(row)
    for name, trace in traces.items():
        width = 1 if name == "line" else 4
        if [t for t, _ in trace] != [0, 10, 20, 30, 40]:
            raise ValueError("Expected five input records per channel")
        if any(len(s) != width or set(s) - set("01xz") for _, s in trace):
            raise ValueError("Unexpected symbols")
    return traces


def inspect(trace, t):
    changes = []
    for tick, bits in trace:
        ones = int(bits.replace("x", "0").replace("z", "0"), 2)
        pair = ones, ("x" in bits or "z" in bits)
        if not changes or changes[-1][1] != pair:
            changes.append((tick, pair))
    raw = [s for tick, s in trace if tick <= t][-1]
    last, (ones, flagged) = [v for v in changes if v[0] <= t][-1]
    label = ("x" if len(raw) == 1 else "X") if flagged else format(ones, "X")
    prev = max((tick for tick, _ in changes if tick < t), default="-")
    after = min((tick for tick, _ in changes if tick > t), default="-")
    return raw, label, last, prev, after


def pair_totals():
    words = ["".join(bits) for bits in product("01xz", repeat=4)]
    counts = Counter()
    for a, b in product(words, repeat=2):
        trace = [(1, a), (3, b)]
        first = inspect(trace, 1)
        second = inspect(trace, 3)
        if a == b:
            key = "repeat"
        elif second[2] == 1:
            key = "merged_distinct"
        elif first[1] == second[1]:
            key = "kept_same_label"
        else:
            key = "kept_new_label"
        counts[key] += 1
    return counts


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--signal", choices=["line", "data"], default="data")
    cli.add_argument("--ns", type=int, default=20)
    cli.add_argument("--check", action="store_true", help="Compare every tick with the Rust reference")
    cli.add_argument("--pairs", action="store_true", help="Tally all pairs of four-bit inputs")
    args = cli.parse_args()
    if args.pairs:
        for key, total in sorted(pair_totals().items()):
            print(key, total)
    if not 0 <= args.ns <= 50:
        cli.error("--ns must be in 0..50")
    traces = read_sample()
    if args.check:
        lines = ["ns\tname\tlabel\tlast_tick\tprev_tick\tnext_tick"]
        for key, trace in traces.items():
            name = "line" if key == "line" else "data[3:0]"
            for t in range(51):
                lines.append("\t".join(map(str, (t, name, *inspect(trace, t)[1:]))))
        if lines != (HERE / "values.tsv").read_text(encoding="ascii").splitlines():
            raise SystemExit("Mismatch with values.tsv")
        print("PASS 102 signal/time combinations")
    raw, label, last, prev, after = inspect(traces[args.signal], args.ns)
    print(f"{args.signal} t={args.ns}ns raw={raw} label={label} last={last} prev={prev} next={after}")


if __name__ == "__main__":
    main()
