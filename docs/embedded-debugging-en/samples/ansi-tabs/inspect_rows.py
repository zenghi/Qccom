"""Read dated QCCOM UTF-8 log records without printing payloads. Python 3.8+."""
import argparse
import csv
from datetime import datetime
from pathlib import Path
import re
import sys

HEADER = ('line', 'dir', 'body_bytes', 'esc', 'tab', 'ascii_space')
PREFIX = re.compile(rb'[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]{3} (RX|TX|RB|##) ')
LIMIT = 1024 * 1024


def messages(path):
    """Keep internal bytes intact. Only remove the physical line terminator."""
    with Path(path).open('rb') as source:
        line = 0
        while True:
            data = source.readline(LIMIT + 1)
            if not data:
                break
            line += 1
            if len(data) > LIMIT:
                raise ValueError(f'line {line} exceeds 1 MiB')
            if data.endswith(b'\n'):
                data = data[:-2] if data.endswith(b'\r\n') else data[:-1]
            prefix = PREFIX.match(data)
            if prefix is None or b'\r' in data:
                raise ValueError(f'line {line} needs a full dated QCCOM prefix and LF or CRLF')
            try:
                datetime.strptime(data[:23].decode('ascii'), '%Y-%m-%d %H:%M:%S.%f')
                data.decode('utf-8')
            except ValueError:
                raise ValueError(f'line {line} has an invalid timestamp or invalid UTF-8') from None
            tag = prefix.group(1).decode('ascii')
            if tag != '##':
                yield line, tag, data[prefix.end():]


def counts(path):
    found = False
    for n, tag, body in messages(path):
        found = True
        yield n, tag, len(body), body.count(b'\x1b'), body.count(b'\t'), body.count(b' ')
    if not found:
        raise ValueError('no RX, TX or RB data rows')


def check():
    folder = Path(__file__).resolve().parent
    word = '中文'.encode('utf-8')
    raw = [b'\x1b[32mOK\x1b[0m\t' + word, b'OK\t' + word, b'OK    ' + word]
    plain = [raw[2]] * 3
    digits = [b.hex(' ').upper().encode('ascii') for b in raw]
    mixed = [left + b' | ' + right for left, right in zip(plain, digits)]
    for name, expected, sizes in [
            ('source', raw, [18, 9, 12]), ('text', plain, [12, 12, 12]),
            ('hex', digits, [53, 26, 35]), ('mixed', mixed, [68, 41, 50])]:
        path = folder / (name + '.log')
        lines = [f'2026-11-18 12:00:00.{i}00 RX '.encode() + b for i, b in enumerate(expected)]
        if path.stat().st_size > 4096 or path.read_bytes().replace(b'\r\n', b'\n') not in (
                b'\n'.join(lines), b'\n'.join(lines) + b'\n'):
            raise ValueError(f'{name}.log differs from the reference')
        if [row[2] for row in counts(path)] != sizes:
            raise ValueError(f'{name}.log has unexpected lengths')
        print(name, sizes)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--check', action='store_true', help='verify the four adjacent examples')
    group.add_argument('--count', metavar='LOG', help='count bytes as stored, skipping ## rows')
    args = parser.parse_args()
    if args.check:
        check()
    else:
        out = csv.writer(sys.stdout, lineterminator='\n')
        out.writerow(HEADER)
        out.writerows(counts(args.count))


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError) as exc:
        raise SystemExit(f'Cannot finish. Discard any partial CSV. {exc}')
