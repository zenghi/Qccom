"""Read QCCOM's example colors back into ohms. Python 3.8+, standard library."""
import argparse
import csv
from decimal import Decimal as D, InvalidOperation
from pathlib import Path

COLORS = "Black Brown Red Orange Yellow Green Blue Violet Gray White".split()
FACTOR = dict(zip(COLORS, range(10)), Gold=-1, Silver=-2)
TOLERANCE = {"Gold": D("0.05"), "Brown": D("0.01")}


def decode(sequence):
    """Decode the 4/5-band sequences and example tolerances used in this lab."""
    parts = sequence.split()
    if len(parts) not in (4, 5):
        raise ValueError("Expected four or five color names")
    digits = 0
    for color in parts[:-2]:
        digits = digits * 10 + COLORS.index(color)
    value = D(digits) * D(10) ** FACTOR[parts[-2]]
    margin = value * TOLERANCE[parts[-1]]
    return value, value - margin, value + margin


def main():
    with Path(__file__).with_name("bands.tsv").open(encoding="utf-8") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("example", nargs="?", choices=list(dict.fromkeys(r["input"] for r in rows)))
    parser.add_argument("--reading", help="hypothetical reading in ohms, e.g. 4700")
    args = parser.parse_args()
    reading = None
    if args.reading is not None:
        try:
            reading = D(args.reading)
        except InvalidOperation:
            parser.error("Use a number in ohms")
        if not reading.is_finite() or reading < 0:
            parser.error("Use finite, nonnegative ohms")
    for row in rows:
        if args.example is not None and args.example != row["input"]:
            continue
        label = f'{row["input"]} / {row["bands"]} bands'
        if row["colors"] == "-":
            print(label, "outside QCCOM range")
            continue
        value, low, high = decode(row["colors"])
        delta = value - D(row["ohms"])
        if value != D(row["represented_ohms"]) or len(row["colors"].split()) != int(row["bands"]):
            raise ValueError("Unexpected band value for " + label)
        note = ""
        if reading is not None:
            note = " inside" if low <= reading <= high else " outside"
        print(f"{label}  {value} ohm  delta {delta:+}  [{low}, {high}]{note}")


if __name__ == "__main__":
    main()
