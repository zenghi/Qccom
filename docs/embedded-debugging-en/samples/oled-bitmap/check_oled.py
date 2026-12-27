"""Check the two supplied 9 x 10 PNG fixtures and 32 reference arrays. Python 3.8+."""
import csv
import hashlib
import itertools
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
CASES = {
    "dot": ("68828e69b6c7e2d529979f75cdb89242785ed736d5e54ecd6e257b7ac5cf27e6", {(1, 8)}),
    "three": ("a4b593e6a1785840928e6cb75d714e372baaa5ad9b3a046b4655549a84eff5a3",
              {(0, 0), (1, 8), (8, 9)}),
}


def load(name):
    data = (HERE / (name + ".png")).read_bytes()
    digest, expected = CASES[name]
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"{name}.png differs from the supplied file")
    # These exact grayscale files have one IDAT and one filter byte per row.
    pixels = zlib.decompress(data[41:-16])
    points = {(x, y) for y in range(10) for x in range(9) if pixels[10*y+x+1] < 128}
    if points != expected:
        raise ValueError(f"{name}.png has unexpected coordinates")
    return points


def pack(points, scan, order, invert):
    result = bytearray(20 if scan == "rows" else 18)
    for x, y in points:
        if scan == "rows":
            offset, bit = 2*y + x//8, x % 8
        elif scan == "page":
            offset, bit = 9*(y//8) + x, y % 8
        else:  # cols and colpages
            offset, bit = 2*x + y//8, y % 8
        result[offset] |= 1 << (7-bit if order == "msb" else bit)
    return bytes(v ^ (255 if invert else 0) for v in result)


def main():
    points = {key: load(key) for key in CASES}
    todo = set(itertools.product(CASES, ("rows", "cols", "page", "colpages"),
                                 ("msb", "lsb"), ("0", "1")))
    with (HERE / "expected.tsv").open(encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f, delimiter="\t"):
            name, scan, order, inv = key = tuple(row[k] for k in ("image", "scan", "order", "invert"))
            todo.remove(key)
            data = pack(points[name], scan, order, inv == "1")
            if data != bytes.fromhex(row["bytes"]):
                raise ValueError(f"Unexpected output for {key}")
            if scan == "page" and order == "msb" and inv == "0":
                print(name, "page MSB", data.hex(" ").upper())
    if todo:
        raise ValueError(f"Missing cases: {todo}")
    print("PASS 2 PNGs, 32 byte arrays")


if __name__ == "__main__":
    main()
