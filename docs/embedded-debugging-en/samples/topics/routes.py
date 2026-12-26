"""Reproduce the MQTT broker exercise. Python 3.9+, standard library, no network."""
import argparse
import csv
import sys

TOPICS = ("lab", "lab/", "lab/temp", "lab//temp", "lab/A/temp", "lab/A/temp/raw",
          "lab/$SYS/temp", "Lab/A/temp", "$SYS/status", "box/status")
# Each bit enables one subscription. A owns two different filters.
SUBS = ((1, "A", "lab/#", 0), (2, "A", "lab/+/temp", 1), (4, "B", "#", 0),
        (8, "C", "$SYS/#", 1), (16, "D", "lab/+", 1))
HEADER = ("topic", "publish_qos", "mask", "hits", "A", "B", "C", "D", "queued")


def matches(filt, topic):
    """Only the valid filters and topic names used by this lab are in scope."""
    parts, levels = filt.split("/"), topic.split("/")
    if topic.startswith("$") and parts[0] in ("#", "+"):
        return False
    tail = parts[-1] == "#"
    required = parts[:-1] if tail else parts
    if len(levels) < len(required) or (not tail and len(levels) != len(required)):
        return False
    return all(f == "+" or f == value for f, value in zip(required, levels))


def route(topic, qos, mask):
    # Assume one open, writable queue per simulated client.
    hits = 0
    queues = {}
    for bit, client, filt, granted in SUBS:
        if mask & bit and matches(filt, topic):
            hits += 1
            queues[client] = max(queues.get(client, 0), min(qos, granted, 1))
    return (topic, qos, mask, hits, *(queues.get(k, "-") for k in "ABCD"), len(queues))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--mask", type=int, default=31, help="enabled subscription bits, 0 to 31")
    mode.add_argument("--all", action="store_true", help="emit all 32 combinations")
    args = parser.parse_args()
    if not 0 <= args.mask <= 31:
        parser.error("mask must be between 0 and 31")
    masks = range(32) if args.all else [args.mask]
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(HEADER)
    for topic in TOPICS:
        for qos in (1, 0):
            for mask in masks:
                writer.writerow(route(topic, qos, mask))


if __name__ == "__main__":
    main()
