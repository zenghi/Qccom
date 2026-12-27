"""Compare two four-byte examples, in memory. Never reads or writes a device.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
from pathlib import Path
import zlib

A = bytes.fromhex("10 20 30 40")
B = bytes.fromhex("30 41 50 60")
ROOT = Path(__file__).resolve().parent


def merged(offset, data, order, fill):
    a = dict(enumerate(A, 0x1000))
    b = dict(enumerate(data, 0x1000 + offset))
    image = {**a, **b} if order == "AB" else {**b, **a}
    shared = sorted(a.keys() & b.keys())
    changed = [k for k in shared if a[k] != b[k]]
    if fill != "off":
        for k in range(min(image), max(image) + 1):
            image.setdefault(k, int(fill, 16))
    payload = bytes(image[k] for k in sorted(image))
    crc = f"{zlib.crc32(payload):08X}"
    chunks = []
    for addr in sorted(image):
        if addr - 1 not in image:
            chunks.append(f"{addr:04X}={image[addr]:02X}")
        else:
            chunks[-1] += f" {image[addr]:02X}"
    return shared, changed, " / ".join(chunks), len(payload), crc


def check():
    with (ROOT / "cases.tsv").open(encoding="utf-8", newline="") as src:
        rows = list(csv.DictReader(src, delimiter="\t"))
    for row in rows:
        shared, changed, parts, n, crc = merged(
            int(row["offset"]), bytes.fromhex(row["B_hex"]), row["order"], row["fill"])
        if (len(shared), parts, n, crc) != (
                int(row["overlap"]), row["segments"], int(row["bytes"]), row["crc32"]):
            raise ValueError(f"reference mismatch: {row}")
    print(f"Checked {len(rows)} reference rows")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offset", type=int, choices=range(7), default=2,
                        help="B starts this many bytes after 0x1000")
    parser.add_argument("--b", default=B.hex(" "), help="four hex bytes in quotes")
    parser.add_argument("--fill", choices=["off", "FF", "00"], default="off")
    parser.add_argument("--check", action="store_true", help="verify cases.tsv first")
    parser.add_argument("--samples", type=Path, help="write A.bin and B.bin to a NEW folder")
    args = parser.parse_args()
    try:
        data = bytes.fromhex(args.b)
    except ValueError:
        parser.error("expected four hex bytes")
    if len(data) != 4:
        parser.error("expected four hex bytes")
    if args.check:
        check()
    if args.samples:
        try:
            args.samples.mkdir()
            for name, sample in (("A.bin", A), ("B.bin", data)):
                with (args.samples / name).open("xb") as f:
                    f.write(sample)
        except OSError as exc:
            parser.error(str(exc))
    print(f"A @ 0x1000, B @ 0x{0x1000+args.offset:04X}, fill={args.fill}")
    for order in ("AB", "BA"):
        shared, changed, parts, n, crc = merged(args.offset, data, order, args.fill)
        print(f"{order}  {parts}  ({n} bytes)  CRC32 {crc}")
    for name, addresses in (("overlap", shared), ("changed", changed)):
        print(name, len(addresses), " ".join(f"0x{k:04X}" for k in addresses))


if __name__ == "__main__":
    main()
