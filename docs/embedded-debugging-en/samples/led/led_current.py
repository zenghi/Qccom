"""Explore a single LED in series with a resistor. Python 3.9+, no dependencies.

python3 led_current.py           # all 48 combinations as CSV
python3 led_current.py 360 5     # eight endpoints for 360 ohms, 5 percent
This is an illustrative constant-Vf model. No hardware or network access.
"""
import argparse
import csv
import sys
from decimal import Decimal as D
from itertools import product

E24 = (100, 110, 120, 130, 150, 160, 180, 200, 220, 240, 270, 300,
       330, 360, 390, 430, 470, 510, 560, 620, 680, 750, 820, 910)
SUPPLY_MV = (3135, 3465)
FORWARD_MV = (1800, 2200)
LOW_MA, HIGH_MA = D('2.5'), D('5')


def endpoints(ohms, tol):
    for vs, vf, sign in product(SUPPLY_MV, FORWARD_MV, (-1, 1)):
        actual = D(ohms) * (100 + sign * tol) / 100
        current = (vs - vf) / actual  # mV / ohm = mA
        yield vs, vf, actual, current


def summary(ohms, tol):
    values = [row[-1] for row in endpoints(ohms, tol)]
    lo, hi = min(values), max(values)
    return ohms, tol, f'{lo:.12f}', f'{hi:.12f}', int(LOW_MA <= lo and hi <= HIGH_MA)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ohms', type=int, nargs='?', choices=E24)
    parser.add_argument('tol', type=int, nargs='?', choices=(1, 5))
    args = parser.parse_args()
    out = csv.writer(sys.stdout, lineterminator='\n')
    if args.ohms is None:
        out.writerow(['ohms', 'tol', 'lo_ma', 'hi_ma', 'pass'])
        out.writerows(summary(r, t) for r, t in product(E24, (1, 5)))
    elif args.tol is None:
        parser.error('Include the tolerance, e.g. 360 5')
    else:
        out.writerow(['vs_mv', 'vf_mv', 'actual_ohms', 'current_ma', 'in_range'])
        for vs, vf, r, ma in endpoints(args.ohms, args.tol):
            out.writerow([vs, vf, f'{r:.2f}', f'{ma:.12f}', int(LOW_MA <= ma <= HIGH_MA)])


if __name__ == '__main__':
    main()
