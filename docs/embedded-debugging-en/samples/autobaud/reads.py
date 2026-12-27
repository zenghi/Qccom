"""QCCOM Auto, one candidate with 7-bit data. No serial port or packages needed.

All given reads complete in one sampling window. Other rates are silent,
every port open succeeds and each listed size is a nonempty read.
This example models ASCII only, including control bytes.
"""
import argparse
import csv
import sys

ORDER = (115200, 9600, 921600, 57600, 460800, 230400, 38400, 19200, 1500000,
         2000000, 74880, 4800, 1000000, 500000, 256000, 3000000, 2400, 1200)
LINES = (b"READ\r\n", b"READY\r\n", b"READY!\r\n")


def evaluate(data, sizes):
    """Return the retained bytes, readable byte count and final decision."""
    if not sizes or min(sizes) < 1 or sum(sizes) != len(data):
        raise ValueError("read sizes must be positive and add up to the byte count")
    if not 1 <= len(data) <= 512 or not data.isascii():
        raise ValueError("use 1 to 512 bytes in the range 00 to 7F")
    kept = data[min(2, sizes[0]):]
    good = sum(32 <= b <= 126 or b in (9, 10, 13, 27) for b in kept)
    return kept, good, len(kept) >= 6 and 5 * good >= 4 * len(kept)


def partitions(length):
    """A set bit means a cut after that byte, starting at the low bit."""
    for mask in range(1 << (length - 1)):
        cuts = [0] + [i + 1 for i in range(length - 1) if mask & (1 << i)] + [length]
        yield [end - start for start, end in zip(cuts, cuts[1:])]


def table():
    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow(("hex", "reads", "kept_hex", "readable", "kept", "accepted"))
    for data in LINES:
        for sizes in partitions(len(data)):
            kept, good, ok = evaluate(data, sizes)
            out.writerow((data.hex().upper(), "+".join(map(str, sizes)),
                          kept.hex().upper(), good, len(kept), int(ok)))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--csv", action="store_true", help="all 224 splits of the three examples")
    p.add_argument("--baud", type=int, help="the only rate with data (default 115200)")
    p.add_argument("--hex", help="ASCII bytes in hex (default 52 45 41 44 59 0D 0A)")
    p.add_argument("--reads", type=int, nargs="+", help="sizes, e.g. 1 6 (default one read)")
    args = p.parse_args()
    if args.csv:
        if any(v is not None for v in (args.baud, args.hex, args.reads)):
            p.error("--csv uses fixed samples. Run it without other options.")
        table()
        return
    baud = 115200 if args.baud is None else args.baud
    if baud < 1:
        p.error("use a positive baud rate")
    try:
        data = LINES[1] if args.hex is None else bytes.fromhex(args.hex)
        sizes = args.reads or [len(data)]
        kept, good, ok = evaluate(data, sizes)
    except ValueError as exc:
        p.error(str(exc))
    if baud not in ORDER:
        print(f"{baud} is outside the Auto list. Set it manually.")
        return
    print(f"candidate {ORDER.index(baud) + 1} of {len(ORDER)} at {baud} baud")
    print(f"reads={'+'.join(map(str, sizes))}  kept={kept!r}  bytes={len(kept)}")
    if not kept:
        print("no retained data")
        return
    print(f"readability={good}/{len(kept)} ({good / len(kept):.2%})")
    print("accepted" if ok else "rejected")


if __name__ == "__main__":
    main()
