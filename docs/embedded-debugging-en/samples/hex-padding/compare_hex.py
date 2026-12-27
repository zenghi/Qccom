"""Compare manual HEX input in two QCCOM tools, offline. Python 3.8+.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
Only the documented ASCII subset is accepted. No serial or network I/O.
"""
import argparse
from pathlib import Path
import re

SAMPLES = {
    "short": "1 2",
    "padded": "01 02",
    "left": "1 23",
    "right": "12 3",
    "prefix": "0x1,0x2",
    "odd": "ABC",
    "colon": "01:02",
    "compact": "0102",
    "three": "1 2 3",
    "middle": "1 02 3",
    "plain": "12 34",
    "mixed": "AA 55 0x01,0d0A",
    "request": "01 03 00 00 00 0A",
    "little": "01 03 00 00 00 0A C5 CD",
    "big": "01 03 00 00 00 0A CD C5",
    "ascii": "31 32 33 34 35 36 37 38 39",
}
HEADER = "case\tinput\tconverter\tchecksums\tcrc16_modbus\tlittle_endian\tbig_endian"


def decode(value):
    if not 1 <= len(value) <= 255:
        raise ValueError("Use 1 to 255 ASCII characters")
    s = value.strip(" \t\r\n")
    if not re.fullmatch(r"(?:0[xX])?[0-9A-Fa-f]+(?:[ \t\r\n,:;-]+(?:0[xX])?[0-9A-Fa-f]+)*", s):
        raise ValueError("Use HEX groups separated by spaces, commas, colons, ; or -")
    parts = re.split(r"[ \t\r\n,:;-]+", re.sub(r"0[xX]", "", s))
    digits = "".join(parts)
    if len(digits) > 64 or len(parts) > 32:
        raise ValueError("Use up to 64 hex digits and 32 groups")
    a = bytes.fromhex("0" * (len(digits) % 2) + digits)
    if ":" in s or any(len(p) > 2 and len(p) % 2 for p in parts):
        return a, None
    return a, bytes.fromhex("".join(p.zfill(2) for p in parts))


def modbus(data):
    value = 0xFFFF
    for b in data:
        value ^= b
        for _ in range(8):
            value = (value >> 1) ^ (0xA001 if value & 1 else 0)
    return value


def hex_bytes(data):
    return data.hex(" ").upper()


def columns(value):
    a, b = decode(value)
    if b is None:
        return hex_bytes(a), "error", "-", "-", "-"
    crc = modbus(b)
    return (hex_bytes(a), hex_bytes(b), f"{crc:04X}",
            hex_bytes(crc.to_bytes(2, "little")), hex_bytes(crc.to_bytes(2, "big")))


def table():
    yield HEADER
    for name, value in SAMPLES.items():
        yield "\t".join([name, value, *columns(value)])


def check():
    ref = Path(__file__).with_name("cases.tsv").read_text(encoding="utf-8")
    if ref.splitlines() != list(table()):
        raise SystemExit("cases.tsv differs")
    if modbus(b"123456789") != 0x4B37 or modbus(bytes.fromhex(SAMPLES["little"])) != 0:
        raise SystemExit("Unexpected CRC")
    lengths = changed = same = 0
    for i in range(256):
        for j in range(256):
            pair = bytes([i, j])
            a, b = decode(f"{i:X} {j:X}")
            if b != pair or decode(hex_bytes(pair)) != (pair, pair):
                raise SystemExit("Pair check failed at " + hex_bytes(pair))
            if a == b:
                same += 1
            elif len(a) != len(b):
                lengths += 1
            else:
                changed += 1
    if (same, lengths, changed) != (61440, 256, 3840):
        raise SystemExit("Unexpected totals")
    print("PASS 16 examples and 65536 ordered pairs")
    print(f"Unpadded: {same} same, {lengths} length differences, {changed} same-length differences")
    print("Two hex digits per byte: 65536 matches")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--hex", metavar="INPUT", help="Example: --hex '12 3'")
    group.add_argument("--check", action="store_true")
    group.add_argument("--table", action="store_true")
    args = parser.parse_args()
    if args.table:
        print(*table(), sep="\n")
    elif args.check:
        check()
    else:
        try:
            values = columns(args.hex)
        except ValueError as exc:
            parser.error(str(exc))
        for k, v in zip(HEADER.split("\t")[2:], values):
            print(k, v, sep="\t")


if __name__ == "__main__":
    main()
