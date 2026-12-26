"""Offline framing exercise. Optional one-shot TCP fixture on 127.0.0.1 only."""
import argparse
import socket
import time

A = bytes.fromhex("AA 55 04 41 0A AA 55 4D")
B = bytes.fromhex("AA 55 02 10 20 31")
STREAM = A + B
BAD = A[:-1] + b"\x4c" + B
HEADER = b"\xaa\x55"
LIMIT_MS = 100


# Times are integer microseconds since the first call to the receiver.
CASES = {
    "100": [(0, A[:7]), (100000, STREAM[7:])],
    "100.999": [(0, A[:7]), (100999, STREAM[7:])],
    "101": [(0, A[:7]), (101000, STREAM[7:])],
    "tail": [(0, A[:7]), (101000, A[7:]), (102000, B)],
    "four": [(0, A[:1]), (45000, A[1:4]), (90000, A[4:7]), (135000, STREAM[7:])],
    "hold": [(0, A[:7])],
    "whole": [(0, STREAM)],
    "bad": [(0, BAD)],
}


def inspect(events, limit=LIMIT_MS):
    """Small teaching model for these short length-prefixed samples only."""
    pending = b""
    previous = None
    rows = []
    for now, chunk in events:
        if previous is not None and (now - previous) // 1000 > limit and pending:
            rows.append(("PARTIAL", pending))
            pending = b""
        previous = now
        pending += chunk
        while True:
            start = pending.find(HEADER)
            if start < 0:
                break
            if start:
                rows.append(("PREFIX", pending[:start]))
                pending = pending[start:]
            if len(pending) < 3:
                break
            size = pending[2] + 4
            if len(pending) < size:
                break
            frame, pending = pending[:size], pending[size:]
            status = "PASS" if (sum(frame[:-1]) % 256) == frame[-1] else "FAIL"
            rows.append((status, frame))
    return rows, pending


def cuts(mask):
    start = 0
    now = 0
    for end in range(1, len(STREAM)):
        if mask & (1 << (end - 1)):
            yield now, STREAM[start:end]
            start = end
            now += 25000
    yield now, STREAM[start:]


def verify():
    good = ([("PASS", A), ("PASS", B)], b"")
    stale = ([("PARTIAL", A[:-1]), ("PREFIX", A[-1:]), ("PASS", B)], b"")
    failed = ([("FAIL", BAD[:8]), ("PASS", B)], b"")
    for name, events in CASES.items():
        for limit in (100, 200):
            expected = good
            if name == "bad":
                expected = failed
            elif name == "hold":
                expected = ([], A[:7])
            elif name in ("101", "tail") and limit == 100:
                expected = stale
            if inspect(events, limit) != expected:
                raise RuntimeError(f"Unexpected result for {name} / {limit} ms")
    if inspect(CASES["tail"][:2]) != ([("PARTIAL", A[:7])], A[7:]):
        raise RuntimeError("A lone trailing byte must remain buffered")
    total = 1 << (len(STREAM) - 1)
    for mask in range(total):
        if inspect(cuts(mask)) != good:
            raise RuntimeError(f"Unexpected result at cut mask {mask}")
    print("PASS: 8 cases at 100 and 200 ms, and 8192 partitions at 25 ms gaps.")
    for name, events in CASES.items():
        print(name, "/ 100 ms")
        rows, pending = inspect(events)
        for state, data in rows + ([("PENDING", pending)] if pending else []):
            print(f"  {state:8} {data.hex(' ').upper()}")


def report():
    """CSV with all cumulative log rows and buffer after each arrival."""
    import csv
    import sys
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["case", "timeout_ms", "step", "time_us", "received_hex",
                     "state", "data_hex"])
    for name, events in CASES.items():
        for limit in (100, 200):
            for step, (now, chunk) in enumerate(events, 1):
                rows, pending = inspect(events[:step], limit)
                if pending:
                    rows.append(("PENDING", pending))
                for state, data in rows:
                    writer.writerow([name, limit, step, now, chunk.hex(" ").upper(),
                                     state, data.hex(" ").upper()])


def serve(case, port):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as server:
        server.bind(("127.0.0.1", port))
        server.listen(1)
        server.settimeout(120)
        print(f"127.0.0.1:{server.getsockname()[1]}", flush=True)
        client, _ = server.accept()
        with client:
            client.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            time.sleep(0.5)
            if case == "late":
                client.sendall(STREAM[:7])
                time.sleep(0.5)
                client.sendall(STREAM[7:])
            else:
                client.sendall(BAD if case == "bad" else STREAM)
            time.sleep(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--csv", action="store_true", help="Print the step-by-step trace as CSV.")
    mode.add_argument("--serve", choices=["whole", "late", "bad"],
                        help="Optional local TCP example, one client, one stream.")
    parser.add_argument("--port", type=int, default=15021, help="Use 0 to choose a free port.")
    args = parser.parse_args()
    if args.csv:
        report()
    elif args.serve:
        if not 0 <= args.port <= 65535:
            parser.error("Port must be between 0 and 65535.")
        try:
            serve(args.serve, args.port)
        except OSError as err:
            raise SystemExit(str(err))
    else:
        verify()
