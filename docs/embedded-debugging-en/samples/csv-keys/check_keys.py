"""Compare paired CSV readings by bus or sensor, using only the standard library.
Based on QCCOM by zenghi - https://github.com/zenghi/QCCOM
"""
import argparse
import csv
import io
import itertools
from collections import Counter, defaultdict, deque
from pathlib import Path

ROOT = Path(__file__).resolve().parent
HEADER = ["bus", "sensor", "mV"]


def load(path):
    with path.open(encoding="utf-8-sig", newline="") as f:
        reader = csv.reader(f, strict=True)
        if next(reader, None) != HEADER:
            raise ValueError("Expected header bus,sensor,mV")
        rows = [r for r in reader if r]
    if not rows:
        raise ValueError("Expected at least one reading")
    for r in rows:
        if len(r) != 3 or not all(x.strip() for x in r):
            raise ValueError("Expected three nonempty fields per row")
        int(r[2])
    return rows


def pair(left, right, key):
    """Pair equal keys in occurrence order, with no added or removed keys."""
    if key not in ("bus", "sensor"):
        raise ValueError("Choose bus or sensor")
    k = HEADER.index(key)
    if Counter(r[k] for r in left) != Counter(r[k] for r in right):
        raise ValueError("Key counts differ. Check spelling, spaces and missing or extra rows.")
    groups = defaultdict(deque)
    for r in right:
        groups[r[k]].append(r)
    out = []
    for a in left:
        b = groups[a[k]].popleft()
        mask = "".join("1" if x.strip() != y.strip() else "0" for x, y in zip(a, b))
        out.append((a, b, int(b[2]) - int(a[2]), mask))
    return out


def differences(pairs):
    """Return the L/R CSV text for the supplied examples, in display order."""
    buf = io.StringIO()
    writer = csv.writer(buf, lineterminator="\n")
    writer.writerow(["status"] + [f"{h} ({s})" for h in HEADER for s in "LR"])
    for a, b, delta, mask in pairs:
        if mask != "000":
            writer.writerow(["changed"] + [v for col in zip(a, b) for v in col])
    return buf.getvalue()


def verify():
    left = load(ROOT / "before.csv")
    if left != [[f"I2C{1 + (i - 1) // 2}", f"T{i}", str(100 * i)] for i in range(1, 5)]:
        raise ValueError("Unexpected before.csv")
    expected = []
    for order in itertools.permutations(left):
        for extra in ("none", "T1", "T2", "T3", "T4"):
            right = [[bus, name, str(int(mv) + (name == extra))] for bus, name, mv in order]
            names = " ".join(r[1] for r in right)
            if names == "T2 T1 T3 T4" and extra in ("none", "T2"):
                file = "changed.csv" if extra == "T2" else "reordered.csv"
                if load(ROOT / file) != right:
                    raise ValueError(f"Unexpected {file}")
            for key in ("bus", "sensor"):
                p = pair(left, right, key)
                changed = sum(m != "000" for _, _, _, m in p)
                if sum(d for _, _, d, _ in p) != (extra != "none"):
                    raise ValueError("Unexpected total")
                if key == "sensor" and changed != (extra != "none"):
                    raise ValueError("Unexpected sensor pairing")
                expected.append([names, extra, key, str(changed),
                                 " ".join(f"{a[1]}>{b[1]}:{d}" for a, b, d, _ in p),
                                 " ".join(m for _, _, _, m in p)])
    with (ROOT / "results.tsv").open(encoding="utf-8", newline="") as f:
        actual = list(csv.reader(f, delimiter="\t"))
    if len(expected) != 240 or expected != actual[1:]:
        raise ValueError("Reference mismatch")
    print("240 comparisons OK")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--left", type=Path, default=ROOT / "before.csv")
    parser.add_argument("--right", type=Path, default=ROOT / "reordered.csv")
    parser.add_argument("--key", choices=("bus", "sensor"), default="bus")
    parser.add_argument("--sort", action="store_true", help="sort by absolute change")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="verify bundled examples only")
    mode.add_argument("--diff", action="store_true", help="print just the differences as CSV")
    args = parser.parse_args()
    try:
        if args.check:
            verify()
            return
        pairs = pair(load(args.left), load(args.right), args.key)
        if args.sort:
            pairs.sort(key=lambda r: -abs(r[2]))
        if args.diff:
            print(differences(pairs), end="")
            return
        print("key", args.key)
        print("left | right | delta_mV | changed_fields")
        for a, b, d, mask in pairs:
            fields = [h for h, bit in zip(HEADER, mask) if bit == "1"]
            print(a[1], b[1], f"{d:+d}", ",".join(fields) or "-", sep=" | ")
        print("changed", sum(m != "000" for _, _, _, m in pairs),
              "total_mV", sum(d for _, _, d, _ in pairs))
    except (OSError, ValueError, csv.Error) as err:
        parser.error(str(err))


if __name__ == "__main__":
    main()
