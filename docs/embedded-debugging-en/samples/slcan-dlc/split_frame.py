"""Trace the data boundary in classic SLCAN samples. Offline, no serial I/O.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent


def split_frame(line):
    """Exercise subset: classic IDs, DLC 0..8, hex bytes, optional hex suffix."""
    if not line or line[0] not in "tTrR":
        raise ValueError("expected t, T, r or R")
    tag = line[0]
    ext = tag.isupper()
    remote = tag in "rR"
    width = 8 if ext else 3
    ident = line[1:1 + width]
    if len(ident) != width or not re.fullmatch("[A-Fa-f0-9]+", ident):
        raise ValueError("incomplete or invalid ID")
    if int(ident, 16) > (0x1FFFFFFF if ext else 0x7FF):
        raise ValueError("ID outside classic CAN range")
    dlc = line[1 + width:2 + width]
    if not dlc or dlc not in "012345678":
        raise ValueError("expected DLC 0..8")
    body = line[2 + width:]
    if not re.fullmatch("[A-Fa-f0-9]*", body):
        raise ValueError("use a continuous hex string after DLC")
    end = 0 if remote else int(dlc) * 2
    if len(body) < end:
        raise ValueError(f"short data field: expected {end} hex digits, found {len(body)}")
    data = body[:end].upper()
    return (ident.upper(), str(remote).lower(), dlc, bytes.fromhex(data).hex(" ").upper(),
            tag + ident.upper() + dlc + data, body[end:])


def examples():
    with (ROOT / "frames.tsv").open(encoding="utf-8", newline="") as source:
        expected = list(csv.reader(source, delimiter="\t"))[1:]
    lines = (ROOT / "frames.txt").read_text(encoding="utf-8").splitlines()
    if len(lines) != 8 or [row[0] for row in expected] != lines:
        raise ValueError("keep the two example files together")
    counts = {}
    for i, line in enumerate(lines, 1):
        try:
            result = split_frame(line)
        except ValueError:
            if line != "t1232":
                raise
            result = ("-",) * 6
        if list(result[:5]) != expected[i-1][1:]:
            raise ValueError(f"reference mismatch on row {i}")
        print(i, line, *result, sep="\t")
        if result[0] != "-":
            counts[result[0]] = counts.get(result[0], 0) + 1
    print("RX", sum(counts.values()), "By ID", counts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lines", nargs="*", help="SLCAN lines without CR/LF")
    args = parser.parse_args()
    print("#\tinput\tID\tRTR\tDLC\tdata\treencoded\tremaining")
    if not args.lines:
        examples()
        return 0
    status = 0
    for i, line in enumerate(args.lines, 1):
        try:
            result = split_frame(line)
        except ValueError as err:
            print(f"row {i}: {err}", file=sys.stderr)
            status = 2
        else:
            print(i, line, *result, sep="\t")
    return status


if __name__ == "__main__":
    sys.exit(main())
