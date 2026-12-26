"""QCCOM loopback lab. Run with Python 3.8+ and stop with Ctrl+C."""
import asyncio

HOST, PORT = "127.0.0.1", 9000


def show(protocol, data):
    print(protocol, data.hex(" ").upper(), flush=True)


async def echo_tcp(reader, writer):
    try:
        while data := await reader.read(4096):
            show("TCP", data)  # A read can contain part of a message or several.
            writer.write(data)
            await writer.drain()
    except ConnectionError:
        pass
    finally:
        writer.close()


class EchoUDP(asyncio.DatagramProtocol):
    def connection_made(self, transport):
        self.transport = transport

    def datagram_received(self, data, sender):
        show("UDP", data)
        self.transport.sendto(data, sender)


async def main():
    async with await asyncio.start_server(echo_tcp, HOST, PORT) as server:
        udp, _ = await asyncio.get_running_loop().create_datagram_endpoint(
            EchoUDP, local_addr=(HOST, PORT)
        )
        try:
            print(f"TCP + UDP on {HOST}:{PORT} | Ctrl+C to stop", flush=True)
            await server.serve_forever()
        finally:
            udp.close()


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except KeyboardInterrupt:
        pass
    except OSError as exc:
        raise SystemExit(f"Cannot open {HOST}:{PORT}: {exc}")
