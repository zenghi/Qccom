"""Filter the eight parsed QCCOM examples offline. No socket or log import.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
from pathlib import Path

ROOT = Path(__file__).resolve().parent
LEVELS = "EMERG ALERT CRIT ERR WARN NOTICE INFO DEBUG ALL".split()


def examples():
    raw = (ROOT / "records.txt").read_text(encoding="utf-8").splitlines()
    with (ROOT / "results.tsv").open(encoding="utf-8", newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    if len(raw) != 8 or len(rows) != len(raw):
        raise ValueError("Keep the supplied eight records and results together")
    for line, row in zip(raw, rows):
        if line.startswith("<"):
            pri = int(line[1:line.index(">")])
            if (str(pri // 8), LEVELS[pri % 8]) != (row["facility"], row["severity"]):
                raise ValueError("Record and parsed priority disagree")
        elif row["severity"] != "-" or row["facility"] != "-":
            raise ValueError("No priority in this record")
    return rows


def reason(row, level, query):
    sev = row["severity"]
    if sev != "-" and LEVELS.index(sev) > LEVELS.index(level):
        return "level"
    fields = " ".join(row[k] for k in ("host", "app", "text"))
    if query.lower() not in fields.lower():
        return "text"
    return "keep"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--level", type=str.upper, choices=LEVELS, default="ALL",
                        help="Single-pass threshold, including more urgent levels")
    parser.add_argument("--query", default="", help="Literal host, app or message text")
    parser.add_argument("--why", action="store_true", help="Also show excluded rows")
    args = parser.parse_args()
    rows = examples()
    kept = []
    for i, row in enumerate(rows, 1):
        status = reason(row, args.level, args.query)
        if status == "keep":
            kept.append(str(i))
        if args.why or status == "keep":
            print(i, status, row["severity"], row["host"], row["app"] or "-",
                  row["text"], sep="\t")
    print(f"{len(kept)}/{len(rows)}  IDs: {','.join(kept) or '-'}")


if __name__ == "__main__":
    main()
