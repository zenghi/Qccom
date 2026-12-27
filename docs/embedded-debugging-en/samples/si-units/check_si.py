"""Check QCCOM SI examples with Python 3.8+. No third-party packages or hardware.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
import math
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent
SCALE = {"p": 1e-12, "n": 1e-9, "u": 1e-6, "µ": 1e-6, "μ": 1e-6,
         "m": 1e-3, "k": 1e3, "K": 1e3, "M": 1e6, "G": 1e9, "R": 1, "r": 1}
DISPLAY = [(1e9, "G"), (1e6, "M"), (1e3, "k"), (1, ""),
           (1e-3, "m"), (1e-6, "µ"), (1e-9, "n"), (1e-12, "p")]
NUMBER = re.compile(r"[+-]?(?:[0-9]+(?:[.][0-9]*)?|[.][0-9]+)(?:[eE][+-]?[0-9]+)?")


def parse(raw):
    """Finite decimal examples only. The suffix is not a unit validation."""
    s = "".join(raw.split()).rstrip("ΩVvAFzHRs").replace("Hz", "")
    scale = 1
    if not NUMBER.fullmatch(s):
        for i, ch in enumerate(s):
            if ch in SCALE:
                scale = SCALE[ch]
                s = s[:i] + ("." + s[i+1:] if s[i+1:] else "")
                break
    if not NUMBER.fullmatch(s):
        return None
    x = float(s) * scale
    return x if math.isfinite(x) else None


def display(x, unit):
    divisor, prefix = next((item for item in DISPLAY if abs(x) >= item[0]), DISPLAY[-1])
    if not x:
        divisor, prefix = 1, ""
    return f"{x / divisor:.3f}".rstrip("0").rstrip(".") + " " + prefix + unit


def timer(clock, target):
    """First ranked result at 50% duty with 16-bit PSC and ARR."""
    if clock is None or target is None:
        return "invalid", None
    if clock <= 0 or target <= 0 or target > clock:
        return "unreachable", None
    total = clock / target
    if total > 65536 ** 2:
        return "unreachable", None
    best = None
    answer = None
    for divider in range(max(1, math.ceil(total / 65536)), 65537):
        quotient = total / divider
        steps = int(quotient) + int(quotient % 1 >= 0.5)
        if steps < 2:
            break
        if steps > 65536:
            continue
        actual = clock / (divider * steps)
        error = (actual - target) / target * 100
        rank = (math.floor(abs(error) * 1e6 + 0.5), -steps)
        if best is None or rank < best:
            best = rank
            answer = (divider - 1, steps - 1, (steps + 1) // 2, actual,
                      display(actual, "Hz"), f"{error:+.4f}%")
        if steps < 4 or rank[0] == 0:
            break
    return ("ok", answer) if answer else ("unreachable", None)


def check(path, kind):
    count = 0
    with path.open(encoding="utf-8", newline="") as source:
        for count, row in enumerate(csv.reader(source, delimiter="\t"), start=0):
            if count == 0:
                continue
            if kind == "units":
                raw, unit, value, text, again = row
                x = parse(raw)
                ok = (x is None and (value, text, again) == ("-", "-", "-")) or (
                    x is not None and value != "-" and x == float(value)
                    and display(x, unit) == text and parse(text) == float(again))
            else:
                left, right, clock, target, state, *fields = row
                c, f = parse(left), parse(right)
                status, result = timer(c, f)
                ok = (c == (None if clock == "-" else float(clock))
                      and f == (None if target == "-" else float(target)) and status == state)
                if result is None:
                    ok = ok and fields == ["-"] * 6
                else:
                    ok = (ok and tuple(map(int, fields[:3])) == result[:3]
                          and float(fields[3]) == result[3] and fields[4:] == list(result[4:]))
            if not ok:
                raise ValueError(f"{path.name} line {count+1}: {row}")
    if not count:
        raise ValueError(f"Empty data in {path.name}")
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--clock", default="72 MHz", help="Timer clock in Hz")
    parser.add_argument("--target", default="20 kHz", help="Target frequency in Hz")
    parser.add_argument("--check", action="store_true", help="Check both TSV files first")
    args = parser.parse_args()
    if args.check:
        for kind in ("units", "timer"):
            print(kind, check(ROOT / (kind + ".tsv"), kind), "rows OK")
    c, f = parse(args.clock), parse(args.target)
    state, answer = timer(c, f)
    def number(x):
        return "invalid" if x is None else f"{x:.13g}"
    print("Clock / target in Hz:", number(c), number(f))
    print("State:", state)
    if answer:
        psc, arr, ccr, actual, label, error = answer
        print("PSC / ARR / CCR:", psc, arr, ccr)
        print("Actual:", label, "=", actual, "Hz", error)
        print("Period:", number(1 / actual), "s")
        print("Displayed value read back in Hz:", number(parse(label)))


if __name__ == "__main__":
    main()
