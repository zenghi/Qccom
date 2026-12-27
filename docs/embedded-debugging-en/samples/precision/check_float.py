"""Compare a complete four-byte float with its QCCOM label. Python 3.9+, offline."""
import argparse
import csv
from decimal import Decimal
import math
from pathlib import Path
import re
import struct

ROOT = Path(__file__).resolve().parent


def read_hex(text):
    if not re.fullmatch(r"(?:[0-9a-fA-F]{2}\s*){4}", text.strip()):
        raise ValueError("Supply exactly four hex bytes, for example '3F 80 00 01'")
    return bytes.fromhex(text)


def describe(raw, order):
    fmt = ">f" if order == "BE" else "<f"
    word = int.from_bytes(raw, "big" if order == "BE" else "little")
    f = struct.unpack(fmt, raw)[0]
    if not math.isfinite(f):
        label = "NaN" if math.isnan(f) else ("-inf" if f < 0 else "inf")
        return word, label, label, "-", "-"
    if f and (abs(f) > 1e12 or abs(f) < 1e-6):
        # Shortest round-tripping digits for the lossless binary64 expansion.
        decimal = Decimal(repr(f))
        mantissa, exp = format(decimal.normalize(), "e").split("e")
        label = f"{mantissa}e{int(exp)}"
    else:
        label = format(f, ".6f").rstrip("0").rstrip(".")
    restored = struct.pack(fmt, float(label))
    exact = format(Decimal.from_float(f), "f")
    return word, label, exact, restored.hex(" ").upper(), str(raw == restored).lower()


def check():
    with (ROOT / "rows.tsv").open(encoding="ascii", newline="") as stream:
        rows = list(csv.DictReader(stream, delimiter="\t"))
    seen = set()
    for row in rows:
        order = row["order"]
        raw = read_hex(row["input"])
        word, label, exact, restored, match = describe(raw, order)
        if (word != int(row["u32"]) or label != row["float_label"]
                or Decimal(exact) != Decimal(row["exact"])
                or restored != row["label_as_f32"] or match != row["identical"]):
            raise ValueError(f"Mismatch in {order} {row['input']}")
        seen.add((order, word))
    anchors = (0x3F800000, 0xBF800000)
    if len(rows) != 68 or seen != {(o, v + n) for v in anchors
                                   for n in range(-10, 7) for o in ("BE", "LE")}:
        raise ValueError("Missing, extra or duplicated sample")
    for sign in ("1", "-1"):
        for order in ("BE", "LE"):
            same = [r for r in rows if r["order"] == order and r["float_label"] == sign]
            if len(same) != 13 or sum(r["identical"] == "true" for r in same) != 1:
                raise ValueError("Unexpected label group")
    print("PASS 68 traces, 34 distinct words, 13 encodings per order for each of 1 and -1")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--check", action="store_true", help="Verify all 68 measurements")
    p.add_argument("--order", choices=["BE", "LE"], default="BE")
    p.add_argument("--hex", help="Four bytes in the specified order")
    args = p.parse_args()
    if args.check:
        check()
    if args.hex is not None or not args.check:
        raw = read_hex(args.hex if args.hex is not None else "3F 80 00 01")
        word, label, exact, restored, match = describe(raw, args.order)
        print(args.order, raw.hex(" ").upper())
        print(f"u32={word} float={label} exact={exact}")
        print(f"label_as_f32={restored} identical={match}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, OverflowError) as exc:
        raise SystemExit(str(exc))
