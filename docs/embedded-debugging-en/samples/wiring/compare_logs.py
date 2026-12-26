#!/usr/bin/env python3
"""Compare two QCCOM wiring logs locally (Python 3.8+).

Run python3 compare_logs.py [OLD.md CURRENT.md]. With no paths, compare the
bundled append.md and fresh.md. Exit 0 means the comparison ran, even when
pairs differ. Exit 2 indicates an input error.

Supports unedited Chinese and English QCCOM Markdown exports up to 4 MiB.
Only the first wiring table is read. Names are case-sensitive, ignoring
outer whitespace. Row order, direction, color, notes and checkmarks do not
affect identity. The report compares endpoint pairs, not electrical nets.
"""

import argparse
from pathlib import Path
import re
import sys

SAMPLES = Path(__file__).resolve().parent
LIMIT = 4 * 1024 * 1024
FORMATS = {
    "# 接线记录 · ": (["#", "从", "接到", "线色", "备注", "已接"], ("## 照片", "## 硬件改动记录")),
    "# Wiring log · ": (["#", "From", "To", "Wire color", "Note", "Done"],
                        ("## Photos", "## Hardware changes")),
}


def cells(line):
    # QCCOM escapes every literal pipe with one extra backslash, leaving
    # existing backslashes intact. Only unescaped pipes mark columns.
    parts = re.split(r"(?<!\\)\|", line)
    if len(parts) != 8 or parts[0] or parts[-1]:
        raise ValueError("expected six pipe-delimited columns")
    return [part.strip().replace(r"\|", "|") for part in parts[1:-1]]


def parse(text):
    lines = text.replace("\r\n", "\n").split("\n")
    fmt = next((v for prefix, v in FORMATS.items() if lines[0].startswith(prefix)), None)
    if not fmt or len(lines) < 4 or lines[1].strip():
        raise ValueError("expected QCCOM wiring log title and table")
    header, sections = fmt
    if cells(lines[2]) != header or cells(lines[3]) != ["---"] * 6:
        raise ValueError("unsupported wiring table header")
    pairs = {}
    ended = False
    for n, line in enumerate(lines[4:], 1):
        if not line.strip():
            ended = True
            continue
        if line in sections:
            break  # Photos and change logs may themselves contain table-like text.
        if ended:
            raise ValueError("unexpected content after wiring table")
        try:
            number, a, b, _, _, _ = cells(line)
            if number != str(n):
                raise ValueError("missing or out-of-order row number")
            if not (a and b and a.isprintable() and b.isprintable()):
                raise ValueError("expected two nonempty printable endpoints")
        except ValueError as error:
            raise ValueError(f"line {n+4}: {error}") from error
        pair = tuple(sorted((a, b)))
        pairs.setdefault(pair, []).append(n)
    return pairs


def read_log(path):
    path = Path(path)
    if (str(path).startswith(("//", "\\\\")) or path.suffix.lower() not in (".md", ".markdown")
            or not path.is_file()):
        raise ValueError(f"{str(path)!r}: expected a local Markdown file")
    with path.open("rb") as stream:
        data = stream.read(LIMIT + 1)
    if len(data) > LIMIT:
        raise ValueError(f"{str(path)!r}: larger than 4 MiB")
    try:
        return parse(data.decode("utf-8-sig"))
    except ValueError as error:
        raise ValueError(f"{str(path)!r}: {error}") from error


def compare(old, current):
    for side, table, other in (("Old", old, current), ("Current", current, old)):
        repeated = {key for key, rows in table.items() if len(rows) > 1}
        yield side + " only", {key: table[key] for key in table.keys() - other.keys()}
        yield side + " duplicates", {key: table[key] for key in repeated}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("files", type=Path, nargs="*", metavar="FILE")
    files = parser.parse_args(argv).files or [SAMPLES / "append.md", SAMPLES / "fresh.md"]
    if len(files) != 2:
        parser.error("give both OLD.md and CURRENT.md, or neither")
    try:
        old, current = map(read_log, files)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    for label, pairs in compare(old, current):
        print(f"{label}: {len(pairs)} pair(s)")
        for (a, b), rows in sorted(pairs.items()):
            print(f"  {a!r} <-> {b!r}  (table rows {', '.join(map(str, rows))})")
    print("These tables cannot verify physical wiring. Review probe changes and manual entries.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
