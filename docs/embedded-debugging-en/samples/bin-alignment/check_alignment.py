"""Verify the three synthetic BIN samples or identify one of the lab's 80 reports.

Usage: python3 check_alignment.py [difference-list.txt]
Only the examples from this lab are recognized. No data is uploaded.
"""
import argparse
from pathlib import Path

HERE = Path(__file__).resolve().parent
HEADER = "# left_addr  right_addr  len  left_bytes  right_bytes"
BASE = bytes(range(0x40, 0x60))


def candidate(position):
    data = bytearray(BASE)
    data[21] = 0xD5
    data.insert(position, 0xE1)
    return bytes(data)


def report(position, align, reverse):
    """Model only this example, with a single unambiguous insertion before 55."""
    left = list(BASE)
    right = list(candidate(position))
    left.insert(position if align else len(left), None)
    if reverse:
        left, right = right, left
    lines = [HEADER]
    for start in range(0, len(left), 16):
        a, b = left[start:start+16], right[start:start+16]
        # Report coordinates use the first actual offset in the row plus column.
        def address(side, column):
            if all(x is None for x in side[start:start+16]):
                return "-"
            base = sum(v is not None for v in side[:start])
            return f"0x{base + column:08X}"

        def show(group):
            return " ".join("--" if x is None else f"{x:02X}" for x in group)

        j = 0
        while j < len(a):
            if a[j] == b[j]:
                j += 1
                continue
            first = j
            while j < len(a) and a[j] != b[j]:
                j += 1
            lines.append("  ".join([address(left, first), address(right, first),
                                    str(j-first), show(a[first:j]), show(b[first:j])]))
    return "\n".join(lines) + "\n"


def identify(text):
    lines = text.splitlines()
    if len(lines) >= 3 and lines[2] == HEADER and all(x.startswith("# ") for x in lines[:2]):
        lines = lines[2:]  # Do not print the stored paths.
    matches = []
    for pos in range(20):
        for align in (False, True):
            for reverse in (False, True):
                if report(pos, align, reverse).splitlines() == lines:
                    matches.append((pos, align, reverse))
    return matches


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report_file", type=Path, nargs="?")
    args = parser.parse_args()
    original = (HERE / "baseline.bin").read_bytes()
    if original != BASE:
        raise SystemExit("Unexpected baseline.bin")
    for position in (15, 16):
        name = f"insert-{position}.bin"
        data = (HERE / name).read_bytes()
        if data != candidate(position):
            raise SystemExit(f"Unexpected {name}")
        raw = sum(x != y for x, y in zip(original, data)) + 1
        print(f"{name}: raw offsets 55 at 0x{original.index(0x55):02X}, "
              f"D5 at 0x{data.index(0xD5):02X}, different bytes with alignment off: {raw}")
        print(report(position, True, False), end="")
    if args.report_file:
        if args.report_file.stat().st_size > 65536:
            raise SystemExit("Expected a short lab report (at most 64 KiB)")
        matches = identify(args.report_file.read_text(encoding="utf-8-sig"))
        if not matches:
            raise SystemExit("No exact match among these 80 lab examples")
        for pos, align, reverse in matches:
            print(f"Match: insertion={pos}, auto-align={align}, baseline on "
                  + ("right" if reverse else "left"))


if __name__ == "__main__":
    main()
