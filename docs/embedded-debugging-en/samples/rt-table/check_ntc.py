"""Check a QCCOM NTC export against a synthetic reference. Python 3.9+, offline."""
import argparse
import csv
import itertools
import math
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent
POINTS = {
    "plain": "0:20000,50:5000", "reverse": "0:20000,50:5000",
    "units": "0:20000,50:5000", "space": "0:20000,50:5",
    "one": "0:20000", "broken": "0:20000", "beta": "-",
}


def read_table(filename, key):
    with (ROOT / filename).open(encoding="utf-8-sig", newline="") as stream:
        rows = list(csv.DictReader(stream, delimiter="\t"))
    result = {r[key]: r for r in rows}
    if len(rows) != len(result):
        raise ValueError(f"Duplicate key in {filename}")
    return result


def expected(fixture, beta, t):
    if fixture in ("one", "broken", "beta"):
        resistance = 10000 * math.exp(beta * (1 / (273.15+t) - 1 / 298.15))
    else:
        end = 5 if fixture == "space" else 5000
        resistance = 20000 * (end / 20000) ** (t / 50)
    return math.floor(4095 * resistance / (10000 + resistance) + 0.5)


def checked_cases():
    cases = read_table("cases.tsv", "case")
    inputs = read_table("inputs.tsv", "fixture")
    if {k: r["points"] for k, r in inputs.items()} != POINTS or len(cases) != 28:
        raise ValueError("Expected seven input fixtures and 28 cases")
    for name, beta, step in itertools.product(POINTS, (3950, 3435), (5, 10)):
        key = f"{name}-{beta}-{step}"
        r = cases[key]
        points = POINTS[name].count(":")
        tag = str(beta) if name == "beta" else "table"
        codes = [expected(name, beta, t) for t in range(0, 51, step)]
        if (r["table_on"] != str(name != "beta").lower() or int(r["valid_rows"]) != points
                or int(r["beta"]) != beta or int(r["step"]) != step or r["header_b"] != tag
                or r["adc_codes"] != ",".join(map(str, codes))):
            raise ValueError(f"Reference mismatch in {key}")
    return cases


def inspect_export(path, row):
    """Read only the comment, three macros and decimal array in QCCOM's own format."""
    with path.open(encoding="utf-8-sig") as stream:
        text = stream.read(8193)
    if len(text) > 8192:
        raise ValueError("Expected only the short QCCOM export, up to 8192 characters")
    prefix = "/* NTC R25=10kΩ B=" + row["header_b"] + " Rs=10kΩ NTC-to-GND Vref=3.3V 12-bit"
    if text.strip().split("\n")[0].strip() != prefix:
        raise ValueError("Unexpected parameter comment. Check B, divider and ADC settings.")
    body = re.sub(r"/\*.*?\*/", " ", text, flags=re.S)
    tokens = re.sub(r"\s+", " ", body).strip()
    match = re.fullmatch(
        r"#define NTC_T_MIN \((\d+)\) #define NTC_T_STEP \((\d+)\) "
        r"#define NTC_N \((\d+)\) static const uint16_t ntc_adc\[NTC_N\] = "
        r"\{ ([0-9, ]+) \};", tokens)
    if not match:
        raise ValueError("Expected the original QCCOM macros and ntc_adc array")
    start, step, count = map(int, match.groups()[:3])
    values = [int(x) for x in match[4].strip().removesuffix(",").split(",")]
    reference = list(map(int, row["adc_codes"].split(",")))
    if (start, step, count, len(values)) != (0, int(row["step"]), len(reference), len(reference)):
        raise ValueError("Check NTC_T_MIN, NTC_T_STEP, NTC_N and array length")
    for i, (got, want) in enumerate(zip(values, reference)):
        if got != want:
            raise ValueError(f"Mismatch at index {i} ({i*step} C): got {got}, expected {want}")
    print(f"PASS {count} ADC entries and parameter comment for {row['case']}")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--case", default="broken-3950-5", help="fixture-beta-step")
    cli.add_argument("--file", type=Path, help="UTF-8 C lookup table exported by QCCOM")
    cli.add_argument("--check", action="store_true", help="Report verification of the reference set")
    args = cli.parse_args()
    cases = checked_cases()
    if args.case not in cases:
        cli.error("Unknown case. See cases.tsv for supported IDs.")
    if args.check:
        print("PASS 28 cases, 238 ADC entries")
    r = cases[args.case]
    print(f"{args.case} valid_rows={r['valid_rows']} B={r['header_b']}")
    print("ADC", r["adc_codes"])
    if args.file:
        inspect_export(args.file, r)


if __name__ == "__main__":
    try:
        main()
    except (KeyError, ValueError, OSError) as exc:
        raise SystemExit(str(exc))
