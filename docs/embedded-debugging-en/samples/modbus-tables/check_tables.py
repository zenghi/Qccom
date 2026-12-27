"""Inspect short Modbus read responses locally. No device or network access.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
from pathlib import Path

ROOT = Path(__file__).resolve().parent
NAMES = {1: "Coils", 2: "Discrete inputs", 3: "Holding registers", 4: "Input registers"}


def sample(fc, address, guide=False):
    if fc == 1:
        return 0
    if fc == 2:
        return int(address == 0)
    if fc == 3 and guide and address in (9, 10):
        return {9: 1111, 10: 2222}[address]
    if address >= 10:
        return 0
    return 100 * (address + 1) if fc == 3 else 1000 + address


def make_example(fc, start, count, guide=False):
    if fc not in NAMES or not 1 <= count <= 16 or not 0 <= start <= 65536 - count:
        raise ValueError("Use FC 01-04, 1-16 items and addresses from 0 to 65535")
    values = [sample(fc, i, guide) for i in range(start, start + count)]
    request = bytes([fc]) + start.to_bytes(2, "big") + count.to_bytes(2, "big")
    if fc <= 2:
        payload = bytearray((count + 7) // 8)
        for index, value in enumerate(values):
            payload[index // 8] |= value << (index % 8)
    else:
        payload = b"".join(v.to_bytes(2, "big") for v in values)
    response = bytes([fc, len(payload)]) + payload
    return request, response, values


def decode(response, count):
    """Decode one successful response PDU with the item's original count."""
    if len(response) < 2 or response[0] not in NAMES or not 1 <= count <= 16:
        raise ValueError("Expected a normal FC 01-04 response and a count of 1-16")
    fc, size = response[:2]
    payload = response[2:]
    expected = (count + 7) // 8 if fc <= 2 else 2 * count
    if size != len(payload) or size != expected:
        raise ValueError("Byte count disagrees with the requested quantity or payload length")
    if fc <= 2:
        bits = int.from_bytes(payload, "little")
        if bits >> count:
            raise ValueError("Unused high bits must be zero for these examples")
        return [(bits >> i) & 1 for i in range(count)]
    return [256 * high + low for high, low in zip(payload[::2], payload[1::2])]


def hexes(data):
    return data.hex(" ").upper()


def check(path, guide):
    with path.open(encoding="utf-8", newline="") as src:
        rows = list(csv.DictReader(src, delimiter="\t"))
    if not rows:
        raise ValueError("Missing reference rows")
    for row in rows:
        fc, addr, count = (int(row[k]) for k in ("function", "start", "count"))
        req, resp, values = make_example(fc, addr, count, guide)
        if (hexes(req) != row["PDU_in"] or hexes(resp) != row["PDU_out"]
                or decode(resp, count) != values or values != list(map(int, row["decoded"].split()))):
            raise ValueError(f"Reference mismatch in {path.name}: {row}")
    return len(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="check both example files first")
    parser.add_argument("--start", type=int, help="first zero-based offset (default 0)")
    parser.add_argument("--count", type=int, help="items, 1-16 (required with --reply)")
    parser.add_argument("--guide", action="store_true", help="use 1111 and 2222 at FC03 offsets 9 and 10")
    parser.add_argument("--reply", help="decode a response PDU without transport headers or trailer")
    a = parser.parse_args()
    if a.check:
        for name, guide in [("defaults.tsv", False), ("guide.tsv", True)]:
            print(name, check(ROOT / name, guide), "rows OK")
    try:
        if a.reply is not None:
            if a.count is None or a.start is not None or a.guide:
                parser.error("--reply needs --count only. A response does not carry the start offset.")
            data = bytes.fromhex(a.reply)
            values = decode(data, a.count)
            print(NAMES[data[0]], *values)
            return
        start = 0 if a.start is None else a.start
        count = 2 if a.count is None else a.count
        print("Guide sample" if a.guide else "Fresh simulator", "start", start, "count", count)
        for fc in (3, 4, 1, 2):
            request, response, values = make_example(fc, start, count, a.guide)
            print(f"FC{fc:02d} {NAMES[fc]} | {hexes(request)} | {hexes(response)} |", *values)
    except ValueError as err:
        parser.error(str(err))


if __name__ == "__main__":
    main()
