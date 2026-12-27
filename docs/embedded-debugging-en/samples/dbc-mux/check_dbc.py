"""Offline checker for the fictional temperature station in temperatures.dbc.
It implements only the supplied mapping. No CAN adapter, serial port or network.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent
COLUMNS = ("step", "case", "record", "mode", "new_inlet", "new_outlet", "last_inlet", "last_outlet")
CASES = (
    ("inlet", "t3213010201"), ("outlet", "t3213020201"),
    ("mode3", "t3213030201"), ("short", "t32120102"),
    ("extended", "T000003213010201"), ("remote", "r3213"),
    ("other", "t3223010201"), ("empty", "t3210"),
    ("zero", "t321301A000"), ("zero2", "t32130200A0"),
)


def read_record(text):
    """Strict reader for the short, timestamp-free text fixtures in this lab."""
    m = re.fullmatch(r"([tTr])([0-9a-fA-F]+)", text)
    if not m:
        raise ValueError("Expected a fixture record without a timestamp")
    prefix, body = m.groups()
    width = 8 if prefix == "T" else 3
    if len(body) <= width or body[width] not in "0123":
        raise ValueError("Use 0 to 3 bytes in this exercise")
    ident, count = int(body[:width], 16), int(body[width])
    if ident > (0x1FFFFFFF if prefix == "T" else 0x7FF):
        raise ValueError("Identifier out of range")
    data = bytes.fromhex(body[width + 1:])
    if len(data) != (0 if prefix == "r" else count):
        raise ValueError("Unexpected payload length")
    return prefix, ident, data


def decode(data, prefix="t", ident=0x321):
    if len(data) > 3:
        raise ValueError("This example accepts up to 3 data bytes")
    if prefix != "t" or ident != 0x321 or not data:
        return {}
    mode = data[0]
    readings = {"Mode": mode}
    if len(data) == 3 and mode in (1, 2):
        name, endian = ("Inlet", "little") if mode == 1 else ("Outlet", "big")
        readings[name] = int.from_bytes(data[1:], endian) / 8 - 20
    return readings


def format_points(points):
    return " ".join(f"321.{k}={v:.3f}" + ("" if k == "Mode" else "degC")
                    for k, v in points.items()) or "(none)"


def replay():
    last = {}
    for i, (slug, record) in enumerate(CASES, 1):
        prefix, ident, data = read_record(record)
        current = decode(data, prefix, ident)
        last.update(current)
        fields = [f"{source[name]:.3f}" if name in source else "-"
                  for source in (current, last) for name in ("Inlet", "Outlet")]
        yield [str(i), slug, record, str(current.get("Mode", "-"))] + fields


def check():
    with (ROOT / "results.tsv").open(encoding="utf-8", newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    if len(rows) != 114 or len({r["sample"] for r in rows}) != 114:
        raise ValueError("Expected 114 distinct records")
    for r in rows:
        prefix, ident, data = read_record(r["sample"])
        expected = ({"t": "std", "T": "ext", "r": "rtr"}[prefix], str(ident), str(len(data)),
                    format_points(decode(data, prefix, ident)))
        if expected != tuple(r[k] for k in ("kind", "id_decimal", "data_bytes", "emitted")):
            raise ValueError(f"Reference mismatch at {r['sample']}")
    with (ROOT / "sequence.tsv").open(encoding="utf-8", newline="") as f:
        if list(csv.reader(f, delimiter="\t")) != [list(COLUMNS)] + list(replay()):
            raise ValueError("Sequence mismatch")
    print("114 single records and 10 replay steps OK")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--payload", help="data bytes for standard ID 0x321, such as '01 02 01'")
    mode.add_argument("--replay", action="store_true", help="show the ten example steps (default)")
    args = p.parse_args()
    try:
        if args.check:
            check()
        elif args.payload is not None:
            print(format_points(decode(bytes.fromhex(args.payload))))
        else:
            print("\t".join(COLUMNS))
            for r in replay():
                print("\t".join(r))
    except (ValueError, OSError, csv.Error) as e:
        p.error(str(e))


if __name__ == "__main__":
    main()
