"""Compare two wire formats on synthetic inputs. No files, devices or network."""
from base64 import b64encode
from io import BytesIO
import json

import cbor2
import msgpack


def read_cbor(data):
    """Keep all top-level items so that trailing bytes are visible."""
    src = BytesIO(data)
    items = []
    while src.tell() < len(data):
        items.append(cbor2.load(src))
    return items


def read_mp(data):
    # These fixed examples deliberately use an integer map key.
    return msgpack.unpackb(data, raw=False, strict_map_key=False)


def check(condition, context):
    if not condition:
        raise ValueError(context)


def main():
    matches = []
    for n in range(256):
        array = cbor2.dumps([n])
        mapping = msgpack.packb({24: n})
        if array == mapping:
            check(array == bytes([0x81, 0x18, n]), n)
            check(read_cbor(array) == [[n]] and read_mp(array) == {24: n}, n)
            matches.append(n)
    check(matches == list(range(24, 128)), matches)
    print(f"Identical bytes for [n] and {{24: n}}: {len(matches)}/256 (24..127)")

    # The outer Python list contains all the top-level CBOR items.
    cases = [
        ("81 18 2A", [[42]], {24: 42}),
        ("81 18 17", [[23]], {24: 23}),
        ("81 18 80", [[128]], {24: {}}),
        ("81 18 CC 80", [[204], []], {24: 128}),
        ("81 18 FF", [[255]], {24: -1}),
    ]
    print("HEX          Base64    CBOR items      MessagePack")
    for hex_text, expected, mapping in cases:
        data = bytes.fromhex(hex_text)
        items, value = read_cbor(data), read_mp(data)
        check((items, value) == (expected, mapping), hex_text)
        encoded = b64encode(data).decode("ascii")
        print(f"{hex_text:<12} {encoded:<9} {items!r:<15} {value!r}")

    first, second = bytes.fromhex("81 18 2A"), bytes.fromhex("81 A2 32 34 2A")
    a, b = read_mp(first), read_mp(second)
    check(a == {24: 42} and b == {"24": 42}, (a, b))
    check(a != b and json.dumps(a) == json.dumps(b), "JSON key conversion")
    print(f"Different keys, same JSON: {a!r} and {b!r} -> {json.dumps(a)}")

    both = read_mp(bytes.fromhex("82 18 2A A2 32 34 2B"))
    check(both == {24: 42, "24": 43}, both)
    # Model the tool's conversion to a JSON object with text keys.
    projected = {str(key): value for key, value in both.items()}
    check(projected == {"24": 43}, projected)
    print(f"After key conversion: {both!r} -> {json.dumps(projected)}")


if __name__ == "__main__":
    main()
