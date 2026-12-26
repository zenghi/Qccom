"""QCCOM CAN period exercise. Reads the included CSV only. No device I/O."""
import argparse
import csv
from fractions import Fraction
from pathlib import Path
import sys

STD = ("STD", "123")
EXT = ("EXT", "00000123")
COLS = ("case", "step", "host_ms", "dir", "format", "id_hex", "data_hex",
        "rx", "tx", "ids", "std_count", "std_gap_ms", "std_period_ms", "std_display_ms",
        "ext_count", "ext_gap_ms", "ext_period_ms", "ext_display_ms")


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


def read_trace():
    source = Path(__file__).with_name("trace.csv")
    events = []
    with source.open(encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f):
            tick = int(row["host_ms"])
            mode, ident = row["format"], row["id_hex"]
            direction, byte = row["direction"], row["data_hex"]
            check(mode in ("STD", "EXT"), "unknown frame format")
            check(0 <= int(ident, 16) < 2 ** (11 if mode == "STD" else 29), "invalid ID")
            check(direction in ("RX", "TX"), "unknown direction")
            check(tick >= (events[-1][0] if events else 0), "out of order")
            check(len(bytes.fromhex(byte)) == 1, "this fixture uses one byte per frame")
            events.append((tick, direction, (mode, ident), byte))
    return events


def scenarios():
    mixed = read_trace()
    rx = [e for e in mixed if e[1] == "RX"]
    extra = [(80 + i * 10, "RX", STD, f"{20 + i:02X}") for i in range(12)]
    zero = [(t, "RX", STD, f"{16 + i:02X}") for i, t in enumerate([0, 0, 10])]
    return {"mixed": mixed, "rx": rx, "steady": mixed + extra, "zero": zero}


def state(stats, key):
    if key not in stats:
        return 0, "", "", ""
    count, _, gap, period = stats[key]
    if period is None:
        return count, "", "", ""
    # Keep full precision until display. None means no interval, unlike zero.
    return count, gap, f"{float(period):.6f}", round(period)


def replay(name, events):
    stats = {}
    rx = tx = 0
    for step, (tick, direction, key, byte) in enumerate(events, 1):
        if direction == "TX":
            tx += 1
        else:
            rx += 1
            count, last, _, previous = stats.get(key, (0, None, None, None))
            gap = None if last is None else tick - last
            period = previous
            if gap is not None:
                period = Fraction(gap) if previous is None else (4 * previous + gap) / 5
            stats[key] = count + 1, tick, gap, period
        yield (name, step, tick, direction, *key, byte, rx, tx, len(stats),
               *state(stats, STD), *state(stats, EXT))


def verify(tables):
    mixed, rx, steady, zero = (tables[k] for k in ("mixed", "rx", "steady", "zero"))
    check([len(t) for t in (mixed, rx, steady, zero)] == [10, 7, 22, 3], "case sizes")
    check(mixed[-1][7:] == (7, 3, 2, 4, 10, "16.400000", 16, 3, 30, "30.000000", 30),
          "unexpected summary")
    check([r[9:] for r in mixed if r[3] == "RX"] == [r[9:] for r in rx], "TX affected RX")
    check(all(r[9:] == mixed[i-1][9:] for i,r in enumerate(mixed) if r[3]=="TX"),
          "TX changed the ID summary")
    check([r[13] for r in steady[10:]] == [15, 14, 13, 13, 12, 12, 11, 11, 11, 11, 11, 10],
          "unexpected recovery")
    check([r[13] for r in zero] == ["", 0, 2], "zero and missing period confused")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=("mixed", "rx", "steady", "zero"))
    parser.add_argument("--csv", action="store_true", help="Print CSV to stdout")
    args = parser.parse_args()
    tables = {k: list(replay(k, events)) for k, events in scenarios().items()}
    verify(tables)
    names = [args.case] if args.case else tables.keys()
    if args.csv:
        writer = csv.writer(sys.stdout, lineterminator="\n")
        writer.writerow(COLS)
        for name in names:
            writer.writerows(tables[name])
    else:
        for name in names:
            print(name, "/ host ms / dir / format / ID / STD period / EXT period")
            for r in tables[name]:
                def ms(v):
                    return "-" if v == "" else str(v) + " ms"
                print(f"{r[1]:2} {r[2]:4}  {r[3]} {r[4]} {r[5]:8} {ms(r[13]):>6} {ms(r[17]):>6}")
        print("PASS: mixed, RX only, recovery and zero-gap checks.")
