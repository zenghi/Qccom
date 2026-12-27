"""Read-only check for QCCOM exports of the 17-byte sample.srec. Python 3.9+."""
import argparse
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = 0x08001000
START = BASE + 4
PAYLOAD = bytes(range(17))
MODES = ["save", "bare"] + [f"cut-{i}" for i in range(18)]


def records(text):
    """Read this example's S0/S3/S5/S7 sequence, including line checksums."""
    lines = text.splitlines()
    kinds = [line[:2] for line in lines]
    if len(lines) < 4 or kinds != ["S0"] + ["S3"] * (len(lines) - 3) + ["S5", "S7"]:
        raise ValueError("Expected S0, S3 data, S5 and S7 in order")
    chunks = []
    for i, line in enumerate(lines, 1):
        row = bytes.fromhex(line[2:])
        if not row or row[0] != len(row) - 1 or sum(row) % 256 != 255:
            raise ValueError(f"Invalid count or checksum on line {i}")
        body = row[1:-1]
        if line.startswith("S3"):
            if not 5 <= len(body) <= 20:
                raise ValueError("Unexpected S3 data length")
            chunks.append((int.from_bytes(body[:4], "big"), body[4:]))
        elif line.startswith("S5") and body != len(chunks).to_bytes(2, "big"):
            raise ValueError("S5 does not match the S3 count")
        elif line.startswith("S7") and len(body) != 4:
            raise ValueError("Expected a four-byte S7 address")
    return chunks, int(lines[-1][4:12], 16)


def example(mode):
    """Yield the split text, expected filename, address, bytes and start field."""
    if mode == "save":
        yield "-", "sample.srec", BASE, PAYLOAD, START
        return
    token = "08001010" if mode == "bare" else f"0x{BASE + int(mode[4:]):08X}"
    cut = int(token, 16 if token.startswith("0x") else 10)
    offset = min(len(PAYLOAD), max(0, cut - BASE))
    if offset:
        yield token, "sample_00000000.srec", BASE, PAYLOAD[:offset], 0
    if offset < len(PAYLOAD):
        yield token, f"sample_{cut:08X}.srec", BASE + offset, PAYLOAD[offset:], 0


def row(mode, item):
    token, name, addr, data, start = item
    return (f"{mode}\t{token}\t{name}\t{addr:08X}\t{addr+len(data):08X}\t"
            f"{len(data)}\t{(len(data)+15)//16}\t{start:08X}")


def verify(path, item):
    _, _, addr, data, start = item
    chunks, actual = records(path.read_text(encoding="ascii"))
    expected = [(addr+i, data[i:i+16]) for i in range(0, len(data), 16)]
    if chunks != expected:
        raise ValueError(f"{path.name}: unexpected S3 addresses, data or grouping")
    if actual != start:
        raise ValueError(f"{path.name}: expected S7 {start:08X}, got {actual:08X}")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--mode", choices=MODES, default="cut-17")
    cli.add_argument("--check", action="store_true", help="Check sample.srec and all rows in the table")
    cli.add_argument("--folder", type=Path, help="Read the expected filenames in one export folder")
    args = cli.parse_args()
    header = "mode\tsplit_at\tfilename\tfirst\texclusive_end\tbytes\ts3_count\ts7_address"
    if args.check:
        verify(HERE / "sample.srec", next(example("save")))
        lines = [header] + [row(m, v) for m in MODES for v in example(m)]
        if lines != (HERE / "results.tsv").read_text(encoding="ascii").splitlines():
            raise ValueError("Unexpected reference table")
        print(f"PASS sample.srec, {len(MODES)} modes and {len(lines)-1} output rows")
    print(header)
    for item in example(args.mode):
        print(row(args.mode, item))
        if args.folder is not None:
            verify(args.folder / item[1], item)
            print("PASS", item[1])


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        raise SystemExit(str(error))
