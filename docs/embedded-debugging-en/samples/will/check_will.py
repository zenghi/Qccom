"""Inspect synthetic QCCOM MQTT 3.1.1 QoS 0 traces offline. Python 3.9+."""
import argparse
import csv
from itertools import product
from pathlib import Path

ROOT = Path(__file__).resolve().parent
TOPIC = b"lab/node/status"
ENDS = ("eof", "normal", "explicit", "explicit_live", "eof_empty", "normal_empty")


def table(name):
    with (ROOT / name).open(encoding="ascii", newline="") as stream:
        return list(csv.DictReader(stream, delimiter="\t"))


def require(ok, message):
    if not ok:
        raise ValueError(message)


def split_frame(text):
    frame = bytes.fromhex(text)
    require(len(frame) >= 2 and frame[1] < 128 and frame[1] == len(frame) - 2,
            "Expected a short MQTT frame with a one-byte Remaining Length")
    return frame[0], frame[2:]


def field(body):
    require(len(body) >= 2, "Missing field length")
    n = int.from_bytes(body[:2], "big")
    require(n <= len(body) - 2, "Truncated field")
    return body[2:2+n], body[2+n:]


def publication(text):
    if text == "-":
        return "-"
    first, body = split_frame(text)
    topic, payload = field(body)
    require(first in (0x30, 0x31) and topic == TOPIC, "Unexpected header or topic")
    return f"{payload.decode('ascii') or 'empty'}:{first:02X}"


def inspect(row, packet):
    end = row["end"]
    seed, will = int(row["online_retain"]), int(row["will_retain"])
    key = f"{end}-{seed}-{will}"
    head, data = split_frame(packet["connect"])
    proto, rest = field(data)
    require(head == 0x10 and proto == b"MQTT" and rest[0] == 4, "Expected MQTT 3.1.1")
    require(rest[1] == 0x06 + 0x20 * will, "Check Clean Session, Will Flag and Will Retain")
    _, body = field(rest[4:])
    topic, body = field(body)
    payload, trailing = field(body)
    empty = end.endswith("_empty")
    require(topic == TOPIC and not trailing and payload == (b"" if empty else b"offline"),
            f"{key} unexpected will topic or payload")
    require(publication(packet["online_tx"]) == f"online:3{seed}", "Initial Retain mismatch")
    require(publication(packet["online_rx"]) == "online:30", "Initial live delivery mismatch")
    graceful = not end.startswith("eof")
    require(packet["close"] == ("E000" if graceful else "TCP_EOF"), "Unexpected close")
    active = end.startswith("explicit")
    require(publication(packet["offline_tx"]) ==
            (("offline:31" if end == "explicit" else "offline:30") if active else "-"),
            "Unexpected status update")
    stored = "online" if seed else "-"
    live = "-"
    if active:
        live = "offline:30"
        if end == "explicit":
            stored = "offline"
    if not graceful:
        live = "empty:30" if empty else "offline:30"
        if will:
            stored = "-" if empty else "offline"
    replay = "-" if stored == "-" else stored + ":31"
    require(publication(packet["live_rx"]) == live and publication(packet["later_rx"]) == replay,
            f"{key} delivery mismatch")
    require([row[k] for k in ("live_after_online", "stored", "new_subscriber")] ==
            [live, stored, replay], f"{key} reference mismatch")
    return f"{key} live={live} stored={stored} late={replay}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", default="eof-1-0", help="end-onlineRetain-willRetain")
    parser.add_argument("--check", action="store_true", help="Verify all traces")
    parser.add_argument("--hex", action="store_true", help="Print key frames for the chosen trace")
    args = parser.parse_args()
    expected = {f"{m}-{a}-{b}" for m, a, b in product(ENDS, (0, 1), (0, 1))}
    rows = table("results.tsv")
    frames = table("frames.tsv")
    cases = {r["end"]+"-"+r["online_retain"]+"-"+r["will_retain"]: r for r in rows}
    packets = {p["case"]: p for p in frames}
    require(len(frames) == len(rows) == 24 and set(packets) == set(cases) == expected,
            "Expected exactly one row for each of 24 scenarios in each file")
    if args.case not in cases:
        parser.error("Unknown case. Try eof-1-0, explicit-1-0 or eof_empty-1-1.")
    if args.check:
        for key in sorted(expected):
            inspect(cases[key], packets[key])
        print("PASS 24 MQTT QoS 0 traces")
    print(inspect(cases[args.case], packets[args.case]))
    if args.hex:
        for name, value in packets[args.case].items():
            if name != "case":
                print(name, value)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, IndexError) as error:
        raise SystemExit(str(error))
