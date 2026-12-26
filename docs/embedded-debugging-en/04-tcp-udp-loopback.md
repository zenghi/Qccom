# Did the other end receive my bytes? A TCP and UDP test with QCCOM

English · [简体中文](../tcp-udp-loopback.zh-CN.md)

A send log shows what you tried to send. To check what arrived, put a second log at the receiving end. This exercise uses [QCCOM](https://www.zenghi.com/en/#download) and a small Python echo server on one computer. No board, account or external server is needed.

## Start the peer

Save [echo.py](samples/network/echo.py) using **Download raw file** on GitHub. In that folder, run `python3 echo.py` on Linux or `py -3 echo.py` on Windows. The script uses only the Python 3.8+ standard library.

```text
TCP + UDP on 127.0.0.1:9000 | Ctrl+C to stop
```

Keep the terminal open. The script listens on IPv4 loopback for both protocols, prints incoming bytes in hex and sends those bytes back. If either port is busy, change `PORT` in the script and the destination port in both tests.

## Send a different marker on each connection

Open **TCP** from the sidebar or find it in **Toolbox** (`Ctrl+Shift+B`). Select **Client**, enter host `127.0.0.1` and port `9000` separately, then connect. For **UDP**, open the toolbox, choose a free local port such as `9001`, and set the same remote host and port. Some builds bind the UDP receiver to all local IPv4 interfaces. On an untrusted network, stick to the TCP test.

On each connection, turn off local send echo, timed sending and HEX send. Choose **no line ending** and **no checksum**. Send each marker once as plain text without quotes.

| Connection | Send | Expected bytes at the Python peer | Expected RX in QCCOM |
| --- | --- | --- | --- |
| TCP | `TCP-41` | `54 43 50 2D 34 31` | `TCP-41` |
| UDP | `UDP-42` | `55 44 50 2D 34 32` | `UDP-42` |

Check the Python terminal first, then the matching **RX** log. TCP can split or combine writes across reads, so compare the bytes in order. Each UDP datagram has its own boundary. A successful TCP test tells you nothing about UDP delivery.

## Try two encodings without changing the server

To preview the bytes, open [QCCOM Serial Lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/en#decode). Select **GBK hello** and **UTF-8 hello**, compare their lengths, then copy either hex sample into QCCOM. The decoder runs in your browser and sends nothing to the device.

On the TCP connection, enable **HEX send**, leave the checksum off and paste one row at a time. The last two bytes already encode CRLF. Use **HEX display** to compare the returned bytes, then switch to text and choose the matching encoding.

| Paste into HEX send | Bytes | Text encoding | Text before CRLF |
| --- | ---: | --- | --- |
| `4F 4B 20 C4 E3 BA C3 0D 0A` | 9 | GBK | `OK 你好` |
| `4F 4B 20 E4 BD A0 E5 A5 BD 0D 0A` | 11 | UTF-8 | `OK 你好` |

The prefix `OK` is part of the sample. The echo server makes no decision about a command. If the bytes match but the Chinese characters look wrong, check the display encoding. An extra `0D 0A` on a text marker points to the line ending setting. If the peer logs a UDP datagram but no reply appears, check the local port and active log.

Disconnect both sessions and press `Ctrl+C` in the Python terminal.

[Illustrated TCP/UDP walkthrough](https://www.zenghi.com/qccom-guides/network/en/tcp-udp/) · [User guide](../USER_GUIDE.md) · [More experiments](README.md)
