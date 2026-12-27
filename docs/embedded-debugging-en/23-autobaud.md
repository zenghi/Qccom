# Why can QCCOM report 100% confidence and still reject a baud rate?

[简体中文](../autobaud.zh-CN.md) · [Offline experiment](samples/autobaud/reads.py) · [Garbled serial text](https://www.zenghi.com/en/faq/serial-garbled/)

If Auto reports both “Data is barely readable” and “best 115200, confidence 100%”, check whether the device printed just one short boot message. **The score measures readability. The winning sample must also contain at least six bytes.**

## When to set the rate yourself

- **The device uses 14400 baud.** Disconnect, select **14400** in the baud menu, match the data bits, parity, stop bits and flow control to the device, then click **Open port**. Of the 19 presets in the versions checked, only 14400 is missing from the automatic scan. Entering it before clicking **⚡ Auto** does not add it to the list.
- **The device prints one line at startup.** Once you know the rate, open the port before resetting a test board that is safe to reset. [Compare the first line of two boot logs](https://www.zenghi.com/qccom-guides/serial/en/putty/) in HEX view. Auto reopens the port at each candidate rate. It can miss the line, and opening the port can reset some boards.
- **The rate is unknown and text keeps arriving.** Set the other port parameters first, then click **⚡ Auto**. The scan changes the rate and keeps the other parameters. On success QCCOM fills in the rate and tries to connect. Verify a few lines of known output before relying on it.

## Seven bytes, two outcomes

Suppose only the 115200 candidate receives data. All other rates open successfully and stay silent. One sampling window contains the seven bytes `52 45 41 44 59 0D 0A`, or `READY\r\n`. The operating system can return the same line in one read or several.

![A single read discards R and E and keeps five bytes. A one-byte read followed by six discards only R and keeps six.](samples/autobaud/reads.svg)

At each rate QCCOM skips up to two bytes from **the first nonempty read only**. If that read returns one byte, the next read counts in full. Both carriage return and line feed count as readable bytes.

| Read sizes | Scored bytes | Readable | Result |
| --- | --- | ---: | --- |
| 7 | `ADY\r\n` | 5/5 | Too short |
| 1 + 6 | `EADY\r\n` | 6/6 | Accepted |
| 2 + 5 | `ADY\r\n` | 5/5 | Too short |

For a more reliable test, have the board print numbered lines continuously during the scan. Splitting a message across two writes cannot guarantee two reads. The driver and timing affect the boundaries.

## Try your own line

Download [reads.py](samples/autobaud/reads.py) and run these commands in its directory with Python 3.8 or later. On Windows you can use `py -3` in place of `python3`. The script never opens a serial port.

```sh
python3 reads.py
python3 reads.py --reads 1 6
python3 reads.py --hex "52 45 41 44 59 21 0D 0A"
python3 reads.py --baud 14400
python3 reads.py --csv > splits.csv
```

The third command adds an exclamation mark. Even one read now leaves six bytes. The fourth checks whether the requested rate is a candidate. The last enumerates all ways to divide three short messages into nonempty reads.

| Input | Bytes | Ways to split | Accepted |
| --- | ---: | ---: | ---: |
| `READ\r\n` | 6 | 32 | 0 |
| `READY\r\n` | 7 | 64 | 32 |
| `READY!\r\n` | 8 | 128 | 128 |

Seven bytes have six possible cut points. To pass, the first byte must be on its own. The other five cuts are optional, giving 32 passing cases. Real read boundaries need not be equally likely, so these counts cannot predict the success rate on a device.

## What if more than one rate gets data?

The [scanner](https://github.com/zenghi/Qccom/blob/07ebaef03185fcbf6d2580a5748ce4443b8281b3/src/serial.rs#L479-L536) ranks samples by readability, breaking ties in favor of longer samples. It stops early when the current sample scores at least 97% with at least 32 bytes. At the end, only the winner is tested against both thresholds of **80% and six bytes**.

Suppose 115200 retains five readable bytes. Next, 9600 retains 39 copies of `A` and one `00` byte. That 97.5% score stops the scan early. The five-byte sample still ranks first at 100%, then fails the length check. The scanner never falls back to the runner-up.

A stream of hex `55` can also score 100% because each byte is an ASCII `U`. To check the actual bit timing, use an oscilloscope or logic analyzer. This [four-trace simulation](https://qccom-lab.violetgoldfinch1.chatgpt.site/uart-en#ref-0-2) shows where to place the cursors.

## Scope of the checks

The [preset and scan lists](https://github.com/zenghi/Qccom/blob/07ebaef03185fcbf6d2580a5748ce4443b8281b3/src/serial.rs#L19-L26) and scanning logic match across v1.9.7, v3.6.0 and the linked revision. Windows and Linux share the candidate list. Check the actual rate on your own adapter and driver.

The Python example covers one candidate receiving bytes in the range `00` through `7F`. We compared all 224 splits against the original Rust functions using in-memory reads and a simulated clock. We also checked the two-candidate example in Rust. The full [scoring function](https://github.com/zenghi/Qccom/blob/07ebaef03185fcbf6d2580a5748ce4443b8281b3/src/serial.rs#L538-L588) also considers UTF-8 and certain double-byte sequences. These tests ran without the desktop client or physical serial hardware.
