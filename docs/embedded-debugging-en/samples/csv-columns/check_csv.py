"""Verify the three QCCOM examples. Only the synthetic format below is supported."""
import argparse
import csv
from pathlib import Path
from statistics import mean

HERE = Path(__file__).resolve().parent
CASES = {
    "peak-200": (159, 200, 160, "temp", 20.25),
    "peak-201": (159, 201, 159, "reference", 25),
    "late-peak": (160, 201, 160, "temp", 20.2484),
}


def check(name, n, peak, expected_count, expected_column, expected_avg):
    with (HERE / (name + ".csv")).open(encoding="utf-8", newline="") as stream:
        rows = list(csv.reader(stream))
    expected = [["sample", "temp", "reference"]]
    for i in range(1, 202):
        value = "20" if i <= n else "60" if i == peak else "NA"
        expected.append([str(i), value, "25"])
    if rows != expected:
        raise SystemExit(name + ".csv differs from the synthetic fixture")
    header, data = rows[0], rows[1:]
    counts = [sum(row[j] != "NA" for row in data[:200]) for j in range(3)]
    column = next(j for j in (1, 2) if counts[j] * 10 >= 8 * len(data[:200]))
    values = [int(row[column]) for row in data if row[column] != "NA"]
    avg = round(mean(values), 4)
    if (counts[1], header[column], avg) != (expected_count, expected_column, expected_avg):
        raise SystemExit("Unexpected values in " + name)
    print(f"{name}.csv  temp {counts[1]}/200  default {header[column]}  "
          f"n={len(values)}  min={min(values)}  max={max(values)}  mean={avg}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify all files (default)")
    parser.parse_args()
    for case, args in CASES.items():
        check(case, *args)
