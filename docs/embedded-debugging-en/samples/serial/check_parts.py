"""Read ordered QCCOM text recordings from one controlled RX counter test."""
import argparse
import io
import re
import sys
from pathlib import Path

HEADER = re.compile(rb"[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]{3} (RX|TX|RB|##) ")
COUNTER = re.compile(rb"seq=([0-9]{1,10})\r?\n")
MAX_LINE = 65536


def records(stream, name):
    """Accept only complete counter lines on RX. Skip other known directions."""
    line_number = 0
    while True:
        line = stream.readline(MAX_LINE + 1)
        if not line:
            break
        line_number += 1
        where = f"{name}:{line_number}"
        if len(line) > MAX_LINE or not line.endswith(b"\n"):
            raise ValueError(f"{where} incomplete line or over 64 KiB")
        header = HEADER.match(line)
        if not header:
            raise ValueError(f"{where} expected a QCCOM timestamp and direction")
        if header[1] == b"RX":
            match = COUNTER.fullmatch(line, header.end())
            if not match:
                raise ValueError(f"{where} expected RX seq= followed by 1-10 digits only")
            yield line_number, int(match[1])


def compare(previous, current):
    if current == previous + 1:
        return "OK"
    if current == previous:
        return "REPEAT"
    if current < previous:
        return "BACKWARD"
    return f"GAP ({current - previous - 1} skipped)"


def check(parts):
    previous = last = None
    issues = total = within = 0
    for name, stream in parts:
        found = False
        for number, current in records(stream, name):
            where = f"{name}:{number}"
            if previous is not None:
                verdict = compare(previous, current)
                # Show every boundary and the first ten anomalies inside parts.
                if not found or (verdict != "OK" and within < 10):
                    kind = "within" if found else "boundary"
                    print(f"{kind} {last} -> {where}  {previous} -> {current}  {verdict}")
                if verdict != "OK":
                    issues += 1
                    if found:
                        within += 1
            previous, last = current, where
            total += 1
            found = True
        if not found:
            raise ValueError(f"{name} has no RX counter records")
    print(f"RX records: {total} | discontinuities: {issues}")
    return int(issues > 0)


def open_parts(paths):
    for path in paths:
        with path.open("rb") as stream:
            yield str(path), stream


def sample(start_ms, values):
    lines = (f"2026-11-18 12:00:00.{ms:03d} RX seq={n:06d}\n"
             for ms, n in enumerate(values, start_ms))
    return io.BytesIO("".join(lines).encode("ascii"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--demo", action="store_true", help="show five synthetic cases in memory")
    parser.add_argument("parts", nargs="*", type=Path, help="files in recording order")
    args = parser.parse_args()
    if args.demo:
        if args.parts:
            parser.error("use --demo alone")
        for values in [(200, 201), (201, 202), (199, 200), (0, 1), (200, 202)]:
            check([("A", sample(0, (198, 199))), ("B", sample(2, values))])
        return 0
    if len(args.parts) < 2:
        parser.error("pass at least two files in order, or use --demo")
    try:
        return check(open_parts(args.parts))
    except (OSError, ValueError) as exc:
        print(f"INCOMPLETE: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
