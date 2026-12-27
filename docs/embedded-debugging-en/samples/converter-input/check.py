"""Offline QCCOM input examples for four UTF-8 rows and uppercase 00..FF.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
This deliberately small model covers only the supplied forms.
"""
from pathlib import Path
import argparse
import json
import re

ROOT = Path(__file__).resolve().parent
ROWS = ("A", "Z", "OK", "41")
SUFFIXES = {"bare": "", "space": " ", "lf": "\n", "row": " \n"}


def hex_of(data):
    return data.hex(" ").upper()


def read_input(s):
    """Only called with ASCII and small, nonnegative decimal numbers."""
    digits = "".join(s.split())
    if " " in s and len(digits) % 2 == 0 and re.fullmatch("[0-9A-F]+", digits):
        return "Hex", s.strip(), hex_of(bytes.fromhex(s))
    if s.strip().isdigit():
        return "Number", s.strip(), hex_of(bytes([int(s, 10)]))
    return "Text", s, hex_of(s.encode("utf-8"))


def log_cases():
    for rx in ROWS:
        original = hex_of(rx.encode("utf-8"))
        for view in ("Text", "Hex", "Mixed"):
            normal = original if view == "Hex" else rx
            line = {"Text": rx, "Hex": original + " ",
                    "Mixed": rx + "   " + original + " "}[view]
            choices = {"none": normal, "row": line + "\n", "drag": normal}
            if view == "Mixed":
                choices["hex-only"] = original
            if view != "Text":
                choices["hex-space"] = original + " "
            for selection, routed in choices.items():
                mode, field, result = read_input(routed)
                yield (view, rx, selection, json.dumps(routed), mode,
                       json.dumps(field), result, original)


def table():
    return "view\tRX\tselection\trouted_JSON\tmode\tfield_JSON\tresult_HEX\toriginal_HEX\n" + "".join(
        "\t".join(r) + "\n" for r in log_cases())


def check():
    log = "".join(f"2026-11-18 12:00:00.{i}00 RX {v}\n" for i, v in enumerate(ROWS))
    if (ROOT / "rows.log").read_text(encoding="utf-8") != log:
        raise SystemExit("Unexpected rows.log")
    if (ROOT / "cases.tsv").read_text(encoding="utf-8") != table():
        raise SystemExit("Unexpected cases.tsv")
    print("PASS 4 messages, 48 selection cases")
    for label, suffix in SUFFIXES.items():
        counts = {"Number": 0, "Text": 0, "Hex": 0}
        matched = 0
        for value in range(256):
            target = f"{value:02X}"
            mode, field, result = read_input(target + suffix)
            counts[mode] += 1
            matched += result == target
        expected = (0, 0, 256, 256) if " " in suffix else (100, 156, 0, 10)
        if (*counts.values(), matched) != expected:
            raise SystemExit("Unexpected counts for " + label)
        print(label, counts, f"{matched}/256 match")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    group = p.add_mutually_exclusive_group(required=True)
    group.add_argument("--check", action="store_true")
    group.add_argument("--table", action="store_true")
    group.add_argument("--byte", metavar="HH", help="Inspect one HEX byte, e.g. 5A")
    args = p.parse_args()
    if args.check:
        check()
    elif args.table:
        print(table(), end="")
    else:
        if not re.fullmatch("[0-9A-Fa-f]{2}", args.byte):
            p.error("Use two hex digits, 00 to FF")
        target = args.byte.upper()
        for label, suffix in SUFFIXES.items():
            s = target + suffix
            mode, field, result = read_input(s)
            print(label, repr(s), mode, repr(field), "=>", result)
        print("Select HEX, then replace the field with", target)


if __name__ == "__main__":
    main()
