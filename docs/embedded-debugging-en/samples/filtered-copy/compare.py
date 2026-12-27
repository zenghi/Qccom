"""Compare two small QCCOM text exports without printing message bodies.

Both inputs must use YYYY-MM-DD HH:MM:SS.mmm DIR text. The second must
be an exact in-order subset of the first, including case and direction.
Requires Python 3.8+ and uses only the standard library. No network access.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
from datetime import datetime
from pathlib import Path
import re
import sys

HERE = Path(__file__).resolve().parent
PREFIX = re.compile(rb"(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{3}) (RX|RB|TX|##) ")
HEADER = ("export_row", "source_row", "direction", "omitted_before",
          "source_delta_ms", "export_delta_ms", "match")


def read_log(path):
    rows = []
    if path.stat().st_size > 16 * 1024 * 1024:
        raise ValueError("Use a smaller file (up to 16 MiB).")
    with path.open("rb") as f:
        for i, raw in enumerate(f, 1):
            if raw.endswith(b"\n"):
                raw = raw[:-1]
                if raw.endswith(b"\r"):
                    raw = raw[:-1]
            m = PREFIX.match(raw)
            if not m:
                raise ValueError(f"Expected a dated QCCOM text record on line {i}.")
            try:
                when = datetime.fromisoformat(m[1].decode("ascii"))
            except ValueError:
                raise ValueError(f"Invalid timestamp on line {i}.") from None
            rows.append((raw, when, m[2].decode("ascii")))
    return rows


def match_rows(original, subset, reverse):
    """Greedy passes bound the first and last possible position of each row."""
    step = -1 if reverse else 1
    pos = len(original) - 1 if reverse else 0
    indices = []
    for record in (reversed(subset) if reverse else subset):
        while 0 <= pos < len(original) and original[pos][0] != record[0]:
            pos += step
        if not 0 <= pos < len(original):
            raise ValueError("No ordered match. Check added status lines, edits or file order.")
        indices.append(pos)
        pos += step
    return indices[::-1] if reverse else indices


def delta(rows, i):
    if not i:
        return None
    diff = rows[i][1] - rows[i - 1][1]
    return max(0, diff // datetime.resolution // 1000)


def compare(original, subset):
    left = match_rows(original, subset, False)
    right = match_rows(original, subset, True)
    previous = -1
    result = []
    for j, (first, last) in enumerate(zip(left, right)):
        unique = first == last
        i = first if unique else None
        skipped = i - previous - 1 if unique and previous is not None else None
        result.append((j + 1, i + 1 if unique else None, subset[j][2], skipped,
                       delta(original, i) if unique else None, delta(subset, j),
                       "unique" if unique else "ambiguous"))
        previous = i
    return result


def check():
    src, pair, single, buf = (read_log(HERE / (n + ".log"))
                              for n in ("three", "two", "one", "buffer"))
    if not (buf[1:] == src and pair == src[::2] and single == src[2:]):
        raise ValueError("Unexpected sample contents.")
    if compare(src, pair) != [(1, 1, "RX", 0, None, None, "unique"),
                              (2, 3, "RX", 1, 100, 1000, "unique")]:
        raise ValueError("Unexpected timing result.")
    if compare(src, single) != [(1, 3, "RX", 2, 100, None, "unique")]:
        raise ValueError("A single row must have no preceding export row.")
    if compare(src + single, single) != [(1, None, "RX", None, None, None, "ambiguous")]:
        raise ValueError("Duplicate records must not be assigned an arbitrary line.")
    try:
        compare(src, buf)
    except ValueError:
        pass
    else:
        raise ValueError("Accepted an added status line.")
    print("PASS four files, 100 to 1000 ms, one-row selection, duplicates and added status")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("files", nargs="*", type=Path, metavar="FILE")
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    if args.check and not args.files:
        check()
    elif len(args.files) == 2 and not args.check:
        rows = compare(*(read_log(f) for f in args.files))
        out = csv.writer(sys.stdout, lineterminator="\n")
        out.writerow(HEADER)
        out.writerows(rows)
        if not rows:
            print("No export records.", file=sys.stderr)
    else:
        p.error("Use --check or supply ORIGINAL.log EXPORT.log in that order.")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as error:
        sys.exit(str(error))
