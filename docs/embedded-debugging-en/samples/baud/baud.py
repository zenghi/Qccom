"""Compare QCCOM OVER16 and STM32F1 HAL UART arithmetic. No serial I/O."""
import argparse
import csv
import sys

CLOCKS = (8_000_000, 12_000_000, 16_000_000, 36_000_000, 72_000_000)
RATES = (9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600,
         1_000_000, 1_500_000, 2_000_000, 3_000_000)


def dividers(clock, target):
    # Positive integers, nearest with ties up (Rust f64::round for these inputs).
    qccom = (2 * clock + target) // (2 * target)
    # The F1 HAL first truncates USARTDIV to two decimal places.
    hundredths = (100 * clock) // (16 * target)
    hal = (16 * hundredths + 50) // 100
    return qccom, hal


def fields(clock, target, brr):
    if not 16 <= brr <= 0xFFFF:
        return ("NA",) * 4
    actual = clock / brr
    error = (actual - target) / target * 100
    # Non-inverted 8N1, 0x55, start edge to leading edge of the stop bit.
    span = 9_000_000 * brr / clock
    return (f"0x{brr:04X}", f"{actual:.1f}", f"{error:+.2f}", f"{span:.6f}")


def table():
    writer = csv.writer(sys.stdout, lineterminator="\n")
    labels = ("brr", "baud", "error_pct", "nine_bits_us")
    writer.writerow(["clock_hz", "target"] + [f"{m}_{k}" for m in ("qccom", "hal") for k in labels])
    for clock in CLOCKS:
        for target in RATES:
            q, h = dividers(clock, target)
            writer.writerow((clock, target) + fields(clock, target, q) + fields(clock, target, h))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("clock_hz", type=int, nargs="?", help="peripheral clock in Hz")
    parser.add_argument("target", type=int, nargs="?", help="target baud")
    parser.add_argument("--brr", help="also check a register in decimal or 0x-prefixed hex")
    args = parser.parse_args()
    c, b = args.clock_hz, args.target
    if c is None and b is None and args.brr is None:
        return table()
    if c is None or b is None or not 1 <= c <= 72_000_000 or not 1 <= b <= 4_500_000:
        parser.error("supply both clock (1..72000000 Hz) and baud (1..4500000)")
    q, h = dividers(c, b)
    rows = [("QCCOM", q), ("F1 HAL", h)]
    if args.brr is not None:
        try:
            value = int(args.brr, 16 if args.brr.lower().startswith("0x") else 10)
        except ValueError:
            parser.error("BRR must be decimal or 0x-prefixed hex")
        if not 16 <= value <= 0xFFFF:
            parser.error("OVER16 BRR must be in 0x0010..0xFFFF")
        rows.append(("Observed", value))
    for label, divider in rows:
        reg, baud, error, span = fields(c, b, divider)
        if reg == "NA":
            print(f"{label:8} outside the OVER16 divider range")
        else:
            print(f"{label:8} {reg} ({divider})  {baud} baud  {error}%  {span} us / 9 bits")


if __name__ == "__main__":
    main()
