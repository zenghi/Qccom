"""Inspect timing in short QCCOM text logs. Python 3.8+, offline, no payload output.

Use one timestamp style per file, with fixed-width milliseconds. UTC or a
fixed local offset is assumed. Undated times share a single nominal day.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
from datetime import datetime
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent
DAY = 86_400_000
FIELDS = ("line", "raw_gap_ms", "delta_ms", "at_ms", "step_ms", "bytes_used", "rule")
EXPECTED = {
    "short": [0, 200, 550],
    "dated": [0, 200, 550],
    "less": [0, 0],
    "edge": [0, 0],
    "over": [0, 43_199_999],
    "missing": [0, 0, 1000, 1000, 1000, 1250],
    "rollback": [0, 1000, 1000, 4000],
    "long-last": [0, 1000, 1000, 4000],
}
PREFIX = re.compile(rb"(?:(\d{4}-\d\d-\d\d) )?(\d\d:\d\d:\d\d\.\d{3})")


def stamp(line):
    m = PREFIX.match(line)
    if not m or (m[1] and len(line) < 27):
        return None, None
    try:
        t = datetime.fromisoformat(((m[1] or b"2000-01-01") + b"T" + m[2]).decode("ascii"))
    except ValueError:
        return None, None
    return bool(m[1]), (t.toordinal() * DAY + t.hour * 3600000 + t.minute * 60000
                        + t.second * 1000 + t.microsecond // 1000)


def analyze(path):
    """Yield offsets on the source time scale, independent of playback speed."""
    style = first = prev = None
    last = used = 0
    with path.open("rb") as stream:
        for n, buf in enumerate(stream, 1):
            used += len(buf)
            line = buf[:-2] if buf.endswith(b"\r\n") else buf.rstrip(b"\n")
            if len(line) > 4 * 1024 * 1024:
                raise ValueError(f"line {n} exceeds 4 MiB")
            dated, now = stamp(line)
            gap = delta = None
            at, rule = last, "missing"
            if now is not None:
                if first is None:
                    first, style = now, dated
                    rule = "origin"
                elif dated != style:
                    raise ValueError(f"line {n} mixes timestamp styles")
                else:
                    elapsed = now - first
                    if elapsed < last - DAY // 2:
                        elapsed += DAY
                        rule = "add-day"
                    else:
                        rule = "hold" if elapsed < last else "direct"
                    at = max(last, elapsed)
                if prev is not None:
                    gap = now - prev
                    delta = max(0, gap)
            yield (n, gap, delta, at, at - last, used, rule)
            prev, last = now, at


def check():
    rows = []
    for name, offsets in EXPECTED.items():
        path = ROOT / (name + ".log")
        trace = list(analyze(path))
        # Git on Windows may expand LF to CRLF. Normalize sample byte counts only.
        cr = 0
        for i, line in enumerate(path.read_bytes().splitlines(keepends=True)):
            cr += line.endswith(b"\r\n")
            row = trace[i]
            trace[i] = (*row[:5], row[5] - cr, row[6])
        if [row[3] for row in trace] != offsets:
            raise ValueError("unexpected offsets in " + name)
        rows.extend([[name] + ["" if v is None else str(v) for v in r] for r in trace])
    with (ROOT / "expected.csv").open(encoding="utf-8", newline="") as f:
        if list(csv.reader(f)) != [["sample", *FIELDS]] + rows:
            raise ValueError("expected.csv differs from the sample results (keep LF endings)")
    print(f"PASS {len(EXPECTED)} logs, {len(rows)} rows")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    g = p.add_mutually_exclusive_group(required=True)
    g.add_argument("--check", action="store_true", help="verify all bundled logs")
    g.add_argument("--log", type=Path, help="print a timing table without message bodies")
    args = p.parse_args()
    try:
        if args.check:
            check()
        else:
            out = csv.writer(sys.stdout, lineterminator="\n")
            out.writerow(FIELDS)
            out.writerows(analyze(args.log))
    except (OSError, ValueError) as error:
        p.error(str(error))
