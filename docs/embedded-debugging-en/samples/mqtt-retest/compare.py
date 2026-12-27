"""Offline model for the 72 bundled QCCOM examples only. Python 3.8+, standard library."""
import argparse
import csv
import io
import json
from pathlib import Path

TOPIC = "bench/01/csq"
ORIGINAL = b"AT+CSQ\r\r\n+CSQ: 27,99\r\n\r\nOK\r\n"
RX = {
    "normal": ORIGINAL,
    "changed": ORIGINAL.replace(b"27", b"17"),
    "missing": ORIGINAL[:9] + ORIGINAL[22:],
    "error": ORIGINAL.replace(b"OK", b"ERROR"),
}
RULES = {"prefix": "+CSQ: *", "strict": "+CSQ: 27,99"}
WANT = '{"csq":27}'
PAIRS = {
    "space": (WANT, '{"csq": 27}'),
    "equal": (WANT, WANT),
    "value": (WANT, '{"csq":17}'),
    "string": (WANT, '{"csq":"27"}'),
    "order": ('{"csq":27,"id":1}', '{"id":1,"csq":27}'),
    "escape": ('{"值":27}', r'{"\u503c":27}'),
    "tail": (WANT, WANT + " "),
    "empty": (WANT, ""),
    "off": ("", ""),
}


def classify(rx_name, rule, pair):
    rx = RX[rx_name]
    want, actual = PAIRS[pair]
    a, b = want.encode(), actual.encode()
    first = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y),
                 min(len(a), len(b)) if a != b else None)
    if b"ERROR\r\n" in rx:
        result, hit = "device_error", None
    elif not (b"+CSQ: 27,99\r\n" in rx or
              (rule == "prefix" and b"+CSQ: 17,99\r\n" in rx)):
        result, hit = "line_miss", None
    else:
        hit = rx.index(b"+CSQ: ")
        result = "pass" if a == b else "mqtt_mismatch"
    return {
        "case": "-".join([rx_name, rule, pair]),
        "rx_bytes": len(rx), "rx_hit": hit,
        "expected_bytes": len(a), "actual_bytes": len(b),
        "first_diff": first, "result": result,
    }


def table():
    out = io.StringIO()
    rows = [classify(rx, rule, pair) for rx in RX for rule in RULES for pair in PAIRS]
    writer = csv.DictWriter(out, fieldnames=list(rows[0]), lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
    return out.getvalue()


def display(rx, rule, pair):
    data = classify(rx, rule, pair)
    expected, actual = PAIRS[pair]
    print(data["case"], data["result"])
    print("RX", RX[rx].hex(" ").upper())
    print("rule", RULES[rule], "hit", data["rx_hit"])
    if pair == "off":
        print("MQTT disabled")
        return
    print("topic", TOPIC)
    for name, text in [("expected", expected), ("actual", actual)]:
        print(name, repr(text), len(text.encode()), "B", text.encode().hex(" ").upper())
    print("first differing payload byte", data["first_diff"])
    if actual:
        print("equal parsed values in this fixture", json.loads(expected) == json.loads(actual))
    if data["rx_hit"] is None:
        print("Payload diff shown for inspection only. Serial check stopped this case.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rx", choices=RX, default="normal")
    parser.add_argument("--rule", choices=RULES, default="prefix")
    parser.add_argument("--pair", choices=PAIRS, default="space")
    parser.add_argument("--check", action="store_true", help="Compare all cases with results.csv")
    args = parser.parse_args()
    if args.check:
        expected = Path(__file__).with_name("results.csv").read_text(encoding="utf-8")
        if table() != expected:
            raise SystemExit("Unexpected result. Check the sample revision.")
        print("PASS 72 cases")
    else:
        display(args.rx, args.rule, args.pair)


if __name__ == "__main__":
    main()
