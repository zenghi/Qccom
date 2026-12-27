"""Compare two bytes using the fictional LAB.CTRL layout. Python 3.8+."""
import argparse
import re

MODES = ('Idle', 'Single', 'Stream', 'Burst')


def byte(text):
    if not re.fullmatch(r'0[xX][0-9A-Fa-f]{1,2}|0b[01]{1,8}|[0-9]{1,3}', text):
        raise argparse.ArgumentTypeError('Use 0xA5, 0b10100101 or 165')
    value = int(text, 0 if text.lower().startswith(('0x', '0b')) else 10)
    if value > 255:
        raise argparse.ArgumentTypeError('LAB.CTRL is an 8-bit example (0..255)')
    return value


def fields(v):
    return v & 1, (v >> 1) & 3, (v >> 4) & 7


def set_mode(v, mode):
    return (v & 0xF9) | (mode << 1)


def compare(left, right):
    for side, v in zip(('A', 'B'), (left, right)):
        en, mode, gain = fields(v)
        print(f'{side}  0x{v:02X}  {v:08b}  EN={en} MODE={mode} ({MODES[mode]}) GAIN={gain}')
    diff = left ^ right
    names = [k for k, mask in [('EN', 1), ('MODE', 6), ('GAIN', 0x70)] if diff & mask]
    bits = [str(i) for i in reversed(range(8)) if diff & (1 << i)]
    print(f'XOR=0x{diff:02X}  named=0x{diff & 0x77:02X}  unnamed=0x{diff & 0x88:02X}')
    print('Changed bits:', ', '.join(bits) or 'none')
    print('Changed fields:', ', '.join(names) or 'none')
    print(f'A  LAB->CTRL = 0x{left:02X}')
    print(f'B  0x00001004: 0x{right:02X}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('a', type=byte)
    parser.add_argument('b', type=byte)
    parser.add_argument('--mode', choices=range(4), type=int, help='Set MODE on both bytes first')
    args = parser.parse_args()
    a, b = args.a, args.b
    if args.mode is not None:
        a, b = set_mode(a, args.mode), set_mode(b, args.mode)
    compare(a, b)


if __name__ == '__main__':
    main()
