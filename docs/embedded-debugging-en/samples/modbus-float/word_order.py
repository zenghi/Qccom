"""Local Modbus TCP exercise. Python standard library, one connection, read-only."""
import argparse
import socket
import struct

DATA = bytes.fromhex('41 C8 41 C8 41 C8 41 F0')


def reply(unit, request):
    fc = request[0]
    if unit != 1:
        return bytes((fc | 128, 11))
    if fc != 3:
        return bytes((fc | 128, 1))
    if len(request) != 5:
        return b'\x83\x03'
    start, count = struct.unpack('>HH', request[1:])
    if not 1 <= count <= 125:
        return b'\x83\x03'
    if start + count > 4:
        return b'\x83\x02'
    return bytes((3, 2 * count)) + DATA[2 * start:2 * (start + count)]


def receive(conn, size):
    buf = bytearray()
    while len(buf) < size:
        data = conn.recv(size - len(buf))
        if not data:
            raise EOFError
        buf.extend(data)
    return bytes(buf)


def serve(port):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
        listener.bind(('127.0.0.1', port))
        listener.listen(1)
        listener.settimeout(300)
        print('127.0.0.1:%d' % listener.getsockname()[1], flush=True)
        print('Read holding registers. Unit 1, address 0, count 4. Disconnect to stop.', flush=True)
        conn, _ = listener.accept()
        with conn:
            conn.settimeout(180)
            while True:
                tx, protocol, size, unit = struct.unpack('>HHHB', receive(conn, 7))
                if protocol or not 2 <= size <= 254:
                    return
                response = reply(unit, receive(conn, size - 1))
                conn.sendall(struct.pack('>HHHB', tx, 0, 1 + len(response), unit) + response)


def check():
    """Exercise every valid read in memory. No connection is opened."""
    words = (0x41C8, 0x41C8, 0x41C8, 0x41F0)
    for start in range(4):
        for count in range(1, 5 - start):
            raw = reply(1, struct.pack('>BHH', 3, start, count))
            expected = b''.join(struct.pack('>H', w) for w in words[start:start + count])
            if raw != bytes((3, len(expected))) + expected:
                raise ValueError('Unexpected FC03 response')
    print('10 read ranges OK. No socket opened.')
    print('offset  raw        ABCD       CDAB')
    for start in (0, 1, 2):
        pair = DATA[2 * start:2 * start + 4]
        decoded = []
        for order in (pair, pair[2:] + pair[:2]):
            value, = struct.unpack('>f', order)
            # Shortest significant-digit count that round-trips for these fixtures.
            for digits in range(1, 10):
                text = format(value, f'.{digits}g')
                if struct.pack('>f', float(text)) == order:
                    decoded.append(text)
                    break
        print(f'{start:04X}    {words[start]:04X} {words[start + 1]:04X}  '
              f'{decoded[0]:<10} {decoded[1]}')
    print('0001 crosses channels. Only 0000 and 0002 start a measurement here.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    options = parser.add_mutually_exclusive_group()
    options.add_argument('--port', type=int, default=15020, help='default 15020, use 0 to pick a free port')
    options.add_argument('--check', action='store_true', help='self-test without opening a socket')
    args = parser.parse_args()
    if not 0 <= args.port <= 65535:
        parser.error('Use a port in 0..65535.')
    try:
        if args.check:
            check()
        else:
            serve(args.port)
    except (EOFError, ConnectionError, KeyboardInterrupt, socket.timeout):
        pass
    except OSError as err:
        raise SystemExit(str(err))
