"""Build five messages from a local readings.proto. See the guide for protoc."""
import argparse

import readings_pb2 as pb


def hex_bytes(data):
    return data.hex(" ").upper()


def outer(body):
    # The largest payload in this exercise is 128 bytes.
    n = len(body)
    if not 1 <= n <= 128:
        raise ValueError("unexpected payload length")
    size = bytes([n]) if n < 128 else bytes.fromhex("80 01")
    return b"\x0a" + size + body


def require(ok, case, name):
    if not ok:
        raise ValueError(f"Hi x {case}: {name}")


def run(count, show):
    payload = b"Hi" * count
    wire = outer(payload)
    expected = [105] * count
    views = (
        pb.TextView(label="Hi" * count),
        pb.BytesView(data=payload),
        pb.NestedView(record=pb.NestedView.Record(reading=expected)),
        pb.PackedView(sample=[72, 105] * count),
    )
    for msg in views:
        cls = type(msg)
        require(msg.SerializeToString() == wire, count, cls.__name__ + " encode")
        require(cls.FromString(wire) == msg, count, cls.__name__ + " decode")

    # Field 9 changes from repeated 0x48 tags to a single 0x4A plus length.
    # The packed body below has 1..64 one-byte integers.
    packed_wire = outer(bytes([0x4A, count]) + b"i" * count)
    for cls, normalized in ((pb.NestedView, wire), (pb.PackedRecordView, packed_wire)):
        for raw in (wire, packed_wire):
            parsed = cls.FromString(raw)
            require(list(parsed.record.reading) == expected, count, cls.__name__ + " values")
            require(parsed.SerializeToString() == normalized, count, cls.__name__ + " re-encode")

    if show:
        print(f"Hi x {count} | {len(wire)} bytes")
        print("  HEX             " + hex_bytes(wire))
        print("  TextView        " + repr(views[0].label))
        print("  BytesView       " + hex_bytes(views[1].data))
        print("  NestedView      " + str(list(views[2].record.reading)))
        print("  PackedView      " + str(list(views[3].sample)))
        print("  PackedRecordView HEX  " + hex_bytes(packed_wire))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--copies", type=int, metavar="N",
                        help="show only the example with N copies of Hi (1 to 64)")
    args = parser.parse_args()
    if args.copies is not None and not 1 <= args.copies <= 64:
        parser.error("--copies must be between 1 and 64")
    for count in range(1, 65):
        run(count, count in (1, 2) if args.copies is None else count == args.copies)
    print("PASS - 64 payloads, four byte-identical views, field 9 packed and unpacked.")


if __name__ == "__main__":
    main()
