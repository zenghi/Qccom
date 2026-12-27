"""Read QCCOM retry CSV. Write five synthetic x,y lines for retries 255..259.
x is wrapping_s and y is capped_s. No serial or network I/O. Python 3.8+.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
import io
from pathlib import Path
import re
import sys


def convert(data):
    cols = csv.reader(io.StringIO(data.decode("utf-8-sig"), newline=""), strict=True)
    if next(cols, None) != ["attempt", "wrapping_s", "capped_s"]:
        raise ValueError("Expected attempt,wrapping_s,capped_s")
    output = []
    last = 0
    for n, row in enumerate(cols, 1):
        if len(row) != 3 or row[0] != str(n) or n > 300:
            raise ValueError(f"Expected attempts 1..300 in order, check data row {n}")
        if any(not re.fullmatch(r"[1-9][0-9]{0,3}", v) or int(v) > 3600 for v in row[1:]):
            raise ValueError(f"Expected integer intervals from 1 to 3600 at attempt {n}")
        if 255 <= n <= 259:
            output.append(f"x:{row[1]},y:{row[2]}")
        last = n
    if last != 300:
        raise ValueError(f"Found {last} attempts, expected 300")
    return "\n".join(output)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("file", nargs="?", type=Path, help="UTF-8 CSV (default stdin)")
    opt = p.parse_args()
    try:
        buf = opt.file.read_bytes() if opt.file else sys.stdin.buffer.read()
        print(convert(buf))
    except (csv.Error, OSError, ValueError) as exc:
        p.error(str(exc))
