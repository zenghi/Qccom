"""Offline QCCOM multiline UTF-8 examples. Python 3.9+. No device or network access."""
import argparse
import csv
import itertools
from pathlib import Path
import re

BASE = Path(__file__).resolve().parent
TAIL = {"none": b"", "lf": b"\n", "cr": b"\r", "crlf": b"\r\n"}


def rows(name, key):
    with (BASE / name).open(encoding="utf-8-sig", newline="") as stream:
        data = list(csv.DictReader(stream, delimiter="\t"))
    index = {row[key]: row for row in data}
    if len(index) != len(data):
        raise ValueError("Duplicate ID in " + name)
    return index


def calculate(text, transport, configured, grouping):
    """Mirror the text path on the supplied multiline fixtures."""
    ending = "none" if transport == "mqtt" else configured
    tail = TAIL[ending]
    lines = text.replace("\r\n", "\n").removesuffix("\n").split("\n")
    if grouping == "lines":
        packets = [s.encode() + tail for s in lines if s.strip()]
    else:
        packets = [(tail or b"\n").join(s.encode() for s in lines) + tail]
    total = sum(map(len, packets))
    shown = sum(min(len(p), 24) for p in packets[:4])
    sample = []
    for i, data in enumerate(packets[:4], 1):
        sample.extend((f"#{i}", data[:24].hex(" ").upper()))
        if len(data) > 24:
            sample.append("…")
    if len(packets) > 4:
        sample.append("…")
    return (ending, str(len(packets)), str(total), str(shown), str(total - shown),
            "|".join(p.hex().upper() for p in packets), " ".join(sample))


def checked():
    inputs = rows("inputs.tsv", "fixture")
    cases = rows("cases.tsv", "case")
    if set(inputs) != {"five", "bytes", "exact", "gap", "space", "blank"} or len(cases) != 96:
        raise ValueError("Expected six inputs and 96 cases")
    for name, mode, ending, grouping in itertools.product(
            inputs, ("serial", "mqtt"), TAIL, ("joined", "lines")):
        key = "-".join((name, mode, ending, grouping))
        entry = inputs[name]
        text = bytes.fromhex(entry["input_hex"]).decode()
        if text.replace("\r", "\\r").replace("\n", "\\n") != entry["escaped_text"]:
            raise ValueError("Input mismatch in " + name)
        if tuple(cases[key].values())[1:] != calculate(text, mode, ending, grouping):
            raise ValueError("Reference mismatch in " + key)
    return cases


def match_serial(want, data):
    if len(data) > 4096 or not re.fullmatch(r"[A-Fa-f0-9 \t\r\n]*", data):
        raise ValueError("Use plain hex bytes only, e.g. 41 0D 0A")
    got = bytes.fromhex(data)
    if want != got:
        pos = next((i for i, (a, b) in enumerate(zip(want, got)) if a != b),
                   min(len(want), len(got)))
        def at(s):
            return f"{s[pos]:02X}" if pos < len(s) else "end"
        raise ValueError(f"First mismatch at offset {pos}: expected {at(want)}, got {at(got)}")
    print(f"PASS serial byte stream ({len(got)} bytes). Packet boundaries are unknown.")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--case", default="five-serial-crlf-lines")
    cli.add_argument("--check", action="store_true", help="Show verification of all reference rows")
    cli.add_argument("--hex", help="One complete, isolated serial capture, in hex without timestamps")
    args = cli.parse_args()
    cases = checked()
    if args.check:
        print("PASS 96 cases from six UTF-8 inputs")
    if args.case not in cases:
        cli.error("Unknown example. See cases.tsv")
    row = cases[args.case]
    print(args.case, "effective ending", row["ending"])
    print(row["packets"], "packets,", row["total"], "bytes,", row["omitted"], "omitted in preview")
    print("Preview", row["preview_hex"] or "(empty)")
    print("Full", row["packets_hex"] or "(empty)")
    if args.hex is not None:
        if "-mqtt-" in args.case:
            cli.error("Compare MQTT payloads individually using the | separators in the Full row.")
        match_serial(bytes.fromhex(row["packets_hex"].replace("|", "")), args.hex)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError) as exc:
        raise SystemExit(str(exc))
