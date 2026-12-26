"""Compare six PWM timer choices at 72 MHz. Python 3.9+, standard library.

Without arguments, print a CSV for all 24 exercises. Supply Hz, counter
width and target duty percent to select one exercise. No device I/O.
"""
import argparse
import csv
import math
import sys
from itertools import product

CLOCK = 72_000_000
HZ = (20000, 1000, 44100)
BITS = (16, 32)
DUTY = (33.3, 50.0, 0.01, 12.5)
FIELDS = ('hz', 'bits', 'target', 'rank', 'psc', 'arr', 'ccr', 'steps',
          'freq_hz', 'err_pct', 'actual_pct')


def nearest_positive(x):
    """Round a nonnegative value to the nearest integer, ties upward."""
    whole = math.floor(x)
    return whole + int(x - whole >= 0.5)


def choices(hz, bits):
    """Search candidate divisors for these three frequencies only."""
    ticks = CLOCK / hz
    # Enumerate the full 16-bit prescaler range for an independent check.
    candidates = []
    for divider in range(1, 65537):
        steps = nearest_positive(ticks / divider)
        if not 2 <= steps <= 2 ** bits:
            continue
        freq = CLOCK / (divider * steps)
        error = 100.0 * ((freq - hz) / hz)
        key = (nearest_positive(abs(error) * 1e6), -steps, divider)
        candidates.append((key, divider - 1, steps, freq, error))
    return sorted(candidates)[:6]


def results(hz, bits, duty):
    for rank, (_, psc, steps, freq, error) in enumerate(choices(hz, bits), 1):
        ccr = nearest_positive((duty / 100) * steps)
        yield (hz, bits, f'{duty:g}', rank, psc, steps - 1, ccr, steps,
               f'{freq:.12f}', f'{error:.12f}', f'{100 * ccr / steps:.12f}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('hz', type=int, nargs='?', choices=HZ)
    parser.add_argument('bits', type=int, nargs='?', choices=BITS)
    parser.add_argument('duty', type=float, nargs='?', choices=DUTY)
    args = parser.parse_args()
    if args.hz is not None and args.duty is None:
        parser.error('Supply all three values, e.g. 20000 16 33.3')
    tests = product(HZ, BITS, DUTY) if args.hz is None else [(args.hz, args.bits, args.duty)]
    out = csv.writer(sys.stdout, lineterminator='\n')
    out.writerow(FIELDS)
    for test in tests:
        out.writerows(results(*test))


if __name__ == '__main__':
    main()
