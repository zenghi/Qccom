"""Replay ten synthetic QCCOM log events locally with the Python standard library.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
from pathlib import Path

HERE = Path(__file__).resolve().parent
KEYS = {"all": "", "timeout": "timeout", "port": "port=2"}
COLUMNS = ("step", "tag", "show_tx", "rx_done", "timeout", "port2", "both",
           "either", "open_rx", "visible", "visible_ids")


def events():
    with (HERE / "events.tsv").open(encoding="utf-8", newline="") as f:
        table = csv.reader(f, delimiter="\t")
        if next(table, None) != ["step", "dir", "text"]:
            raise ValueError("Expected step, dir, text")
        for i, (step, direction, text) in enumerate(table, 1):
            if str(i) != step or direction not in ("RX", "TX"):
                raise ValueError(f"Unexpected event at step {i}")
            text = text.replace(r"\n", "\n").replace(r"\r", "\r")
            if not text or "\\" in text or not text.isascii():
                raise ValueError("Use the supplied ASCII fixtures")
            yield direction, text


def replay(records):
    """Yield (direction, rendered text, complete) rows for these short ASCII inputs."""
    done = []
    tail = ""
    for direction, data in records:
        if direction == "TX":
            if tail:
                done.append(("RX", tail.rstrip("\r"), True))
                tail = ""
            done.append(("TX", data.rstrip("\r\n"), True))
        elif direction == "RX":
            fragments = (tail + data).split("\n")
            done.extend(("RX", s.rstrip("\r"), True) for s in fragments[:-1])
            tail = fragments[-1]
        else:
            raise ValueError(direction)
        yield done + ([("RX", tail.rstrip("\r"), False)] if tail else [])


def summarize(step, rows, tag, show_tx):
    completed = {i: text.lower() for i, (d, text, closed) in enumerate(rows, 1)
                 if d == "RX" and closed}
    a = {i for i, s in completed.items() if KEYS["timeout"] in s}
    b = {i for i, s in completed.items() if KEYS["port"] in s}
    visible = [i for i, (d, text, _) in enumerate(rows, 1)
               if (show_tx if d == "TX" else KEYS[tag] in text.lower())]
    return [str(x) for x in (step, tag, int(show_tx), len(completed), len(a), len(b),
                             len(a & b), len(a | b), int(any(not r[2] for r in rows)),
                             len(visible), ",".join(map(str, visible)) or "-")]


def matrix():
    yield list(COLUMNS)
    for step, rows in enumerate(replay(events()), 1):
        for tag in KEYS:
            for show_tx in (False, True):
                yield summarize(step, rows, tag, show_tx)


def check():
    expected = list(matrix())
    with (HERE / "views.tsv").open(encoding="utf-8", newline="") as f:
        table = list(csv.reader(f, delimiter="\t"))
    if len(expected) != 61 or expected != table:
        raise ValueError("Mismatch in the 60 reference views")
    print("OK: 10 events, 3 filters, 2 TX display settings, 60 views")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--matrix", action="store_true")
    mode.add_argument("--step", type=int, choices=range(1, 11), default=4)
    parser.add_argument("--tag", choices=KEYS, default="timeout")
    parser.add_argument("--hide-tx", action="store_true")
    args = parser.parse_args()
    try:
        if args.check:
            check()
        elif args.matrix:
            for line in matrix():
                print("\t".join(line))
        else:
            rows = list(replay(events()))[args.step - 1]
            result = summarize(args.step, rows, args.tag, not args.hide_tx)
            print("\t".join(COLUMNS))
            print("\t".join(result))
            for i, (d, text, closed) in enumerate(rows, 1):
                if str(i) in result[-1].split(","):
                    print(i, d, "closed" if closed else "open", text, sep="\t")
    except (OSError, ValueError, IndexError, csv.Error) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
