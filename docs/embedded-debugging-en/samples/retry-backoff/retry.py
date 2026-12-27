"""Model QCCOM's offline retry backoff lab with Python 3.8+.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
import hashlib
import io
from pathlib import Path
import sys

CASES = [(1, 30), (3, 10), (1, 1), (60, 60), (60, 61), (1, 3600),
         (60, 3600), (2, 16)]
FIELDS = ("start_s", "cap_s", "first_cap", "first_drop", "wrap_257_s",
          "capped_257_s", "wrap_262_s", "capped_262_s", "wrap_total_s",
          "capped_total_s", "delta_s", "csv_sha256")


def series(start, cap):
    """Return the wrapping and capped intervals, starting at retry 1."""
    if not 1 <= start <= 60 or not start <= cap <= 3600:
        raise ValueError("choose 1 <= start <= 60 and start <= cap <= 3600")
    # The capped sequence doubles until it reaches cap, then stays there.
    capped = [start]
    while capped[-1] < cap:
        capped.append(min(cap, 2 * capped[-1]))
    capped.extend([cap] * (300 - len(capped)))
    # An 8-bit counter restarts after 256 steps. Retry 257 repeats retry 1.
    return capped[:256] + capped[:44], capped


def clipboard(wrap, capped):
    lines = ["attempt,wrapping_s,capped_s"]
    lines.extend(f"{i},{w},{c}" for i, (w, c) in enumerate(zip(wrap, capped), 1))
    return "\n".join(lines).encode("ascii")


def first_drop(wrap):
    return next((i for i in range(2, 301) if wrap[i - 1] < wrap[i - 2]), None)


def check():
    out = io.StringIO()
    writer = csv.writer(out, lineterminator="\n")
    writer.writerow(FIELDS)
    for start, cap in CASES:
        w, c = series(start, cap)
        digest = hashlib.sha256(clipboard(w, c)).hexdigest()
        writer.writerow([start, cap, c.index(cap) + 1, first_drop(w), w[256],
                         c[256], w[261], c[261], sum(w), sum(c), sum(c) - sum(w),
                         digest])
    path = Path(__file__).with_name("cases.csv")
    try:
        expected = path.read_text(encoding="utf-8-sig")
    except (OSError, UnicodeError) as error:
        raise SystemExit(f"Could not read cases.csv beside retry.py ({error})")
    if out.getvalue() != expected:
        raise SystemExit("Mismatch. Check retry.py and cases.csv against the same revision.")
    print(f"PASS {len(CASES)} cases, 300 retries per case, both modes and CSV hashes")


def main():
    args = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    args.add_argument("--start", type=int, help="initial seconds, 1 to 60 (default 1)")
    args.add_argument("--cap", type=int, help="limit in seconds, start to 3600 (default 30)")
    mode = args.add_mutually_exclusive_group()
    mode.add_argument("--csv", action="store_true", help="write Copy results text to stdout")
    mode.add_argument("--check", action="store_true", help="compare all fixtures to cases.csv")
    opt = args.parse_args()
    if opt.check:
        if opt.start is not None or opt.cap is not None:
            args.error("--check takes no interval options")
        return check()
    start = opt.start if opt.start is not None else 1
    cap = opt.cap if opt.cap is not None else 30
    try:
        wrap, capped = series(start, cap)
    except ValueError as error:
        args.error(str(error))
    if opt.csv:
        sys.stdout.buffer.write(clipboard(wrap, capped))
        return
    print(f"300 retries | start {start} s | cap {cap} s | first at cap #{capped.index(cap)+1}")
    print(f"First wrapping drop: {first_drop(wrap) or 'none'}")
    print("retry  wrapping_s  capped_s  difference_s")
    for n in range(256, 263):
        w, c = wrap[n - 1], capped[n - 1]
        print(f"{n:5}  {w:10}  {c:8}  {c-w:12}")
    print(f"Total  {sum(wrap):10}  {sum(capped):8}  {sum(capped)-sum(wrap):12}")


if __name__ == "__main__":
    main()
