"""Check an RX-only QCCOM UTF-8 copy against known text. Python 3.8+, offline."""
import argparse
from datetime import datetime
from pathlib import Path
import re


def read_rows(path):
    with Path(path).open('rb') as f:
        raw = f.read(4 * 1024 * 1024 + 1)
    if len(raw) > 4 * 1024 * 1024:
        raise ValueError("file exceeds 4 MiB")
    lines = raw.decode('utf-8').replace('\r\n', '\n').split('\n')
    if lines[-1] == '':
        lines.pop()
    rows = []
    for i, line in enumerate(lines, 1):
        if (len(line) > 8192 or not line.isprintable() or not re.fullmatch(
                r'[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]{3} RX .+', line)):
            raise ValueError(f"line {i}: expected dated RX with 1–8165 printable characters")
        datetime.strptime(line[:23], '%Y-%m-%d %H:%M:%S.%f')
        rows.append((line[:27], line[27:]))
    return rows


def matches(text, term):
    # QCCOM folds only ASCII case. Ignore neither spaces nor punctuation.
    return term.encode().lower() in text.encode().lower()


def render(text, view):
    if view == 'text':
        return text
    digits = text.encode().hex(' ').upper()
    if view == 'hex':
        return digits
    if view == 'mixed':
        return text + ' | ' + digits
    raise ValueError("unknown view")


def project(rows, view, term):
    return [(prefix, render(body, view)) for prefix, body in rows if matches(body, term)]


def hits(rows, term):
    return [i for i, (_, body) in enumerate(rows, 1) if matches(body, term)]


def check():
    root = Path(__file__).resolve().parent
    for name, base, term, word, digits, expected in [
            ('trio', 'trio', 'ok', 'OK', '4F 4B', ([1, 3], [2])),
            ('pair-zh', 'pair-zh', '', '中文', 'E4 B8 AD', ([1], [2]))]:
        src = read_rows(root / (name + '.log'))
        if (hits(src, word), hits(src, digits)) != expected:
            raise ValueError("source hit mismatch")
        for view in ('text', 'hex', 'mixed'):
            out = project(src, view, term)
            if view != 'text' and out != read_rows(root / f'{base}-{view}.log'):
                raise ValueError("copy mismatch")
            print(name, view, 'word', hits(out, word), 'digits', hits(out, digits))
    print("PASS two sources and four copies. Row numbers refer to each file separately.")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--check', action='store_true')
    p.add_argument('--view', choices=['text', 'hex', 'mixed'])
    p.add_argument('--filter', default='', help='original Matches only query')
    p.add_argument('--find', help='query after reopening')
    p.add_argument('files', nargs='*', metavar='LOG')
    a = p.parse_args()
    if a.check and not (a.view or a.filter or a.find is not None or a.files):
        check()
        return
    if a.check or not a.view or len(a.files) != 2:
        p.error("use --check alone or --view MODE ORIGINAL COPY")
    src, copy = map(read_rows, a.files)
    expected = project(src, a.view, a.filter)
    if not expected:
        raise ValueError("no original rows selected")
    print("Expected RX rows", len(expected), "actual", len(copy))
    if expected != copy:
        raise ValueError("copy differs in row count, order, timestamp or body")
    if a.find is not None:
        print("Matching rows in the copy", hits(copy, a.find))
    print("PASS copy matches the specified view")


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError) as exc:
        raise SystemExit(f"Check failed: {exc}")
