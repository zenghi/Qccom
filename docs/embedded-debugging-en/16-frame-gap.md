# Why does a 135 ms frame survive a 100 ms timeout?

[简体中文](../frame-gap.zh-CN.md) · [Replay four arrivals](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame-en#four-100-4) · [Offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame-gap.zip)

Feed QCCOM four batches at 0, 45, 90 and 135 ms. The first frame spans 135 ms and still passes verification. **The partial frame timeout measures the gap between consecutive batches.** Each gap here is only 45 ms.

## Change just the gap

These two frames contain 14 bytes in total. All bytes are in hex. The length counts payload bytes, so add four for the whole frame. SUM8 keeps the low byte of the sum of the header, length and payload.

| Frame | Header | Length | Payload | SUM8 |
| --- | --- | --- | --- | --- |
| A | AA 55 | 04 | 41 0A AA 55 | 4D |
| B | AA 55 | 02 | 10 20 | 31 |

A contains both a line feed (`0A`) and a second `AA 55` in its payload. Once the framer reads the length, it waits for all eight bytes. Split the stream immediately before A’s checksum. Deliver `4D` and all of B in the second batch.

| Gap | Whole ms | RX rows with a 100 ms timeout |
| --- | ---: | --- |
| [100 ms](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame-en#100-100-2) | 100 | A and B pass |
| [100.999 ms](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame-en#100.999-100-2) | 100 | A and B still pass |
| [101 ms](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame-en#101-100-2) | 101 | Seven bytes of A, then 4D alone, then B |

![At 100 ms 4D completes A. At 101 ms the seven-byte fragment and 4D are unchecked.](samples/frame/gap.svg)

QCCOM drops the fractional part and tests whether the whole milliseconds **strictly exceed** the timeout. At 101 ms, the first two rows have no checksum verdict. Restore the default 200 ms timeout and both frames pass again.

## Watch the pending bytes

- [Stop after seven bytes](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame-en#hold-100-1). Leave RX running with recording off. The framer checks the gap when new bytes arrive. Simply waiting 101 ms leaves the fragment buffered.
- [Deliver just 4D at 101 ms](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame-en#tail-100-2). The seven old bytes become a row. The single byte `4D` stays buffered. Select batch 3. When B arrives at 102 ms, the framer locates its header and emits the preceding `4D` on a separate row.
- [Change 4D to 4C](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame-en#bad-100-1) and deliver all 14 bytes together. A is complete, but SUM8 gives `4D`. QCCOM marks A with “bad checksum” and B passes.

## Try it in QCCOM over loopback

1. In the log toolbar, choose **More (⋯) → Frame format…** and enable **Split by frame format**. You can also find **Protocol framing** under **Display** in the sidebar. In the 3.3.0 source tree, open **More** in the sidebar to reach **Display**.
2. Set **Header** to `AA 55`, **Frame length** to **From length field**, **Offset** to `2`, **Bytes** to `1` and **Whole frame length** to **Length value + 4**. Set **Checksum** to **SUM8** and **Partial frame timeout** to **100 ms**. Use HEX view, show all levels and turn off recording and automatic sends. Leave idle framing alone.
3. Save [frame_gap.py](samples/frame/frame_gap.py). Run the commands below in that folder with Python 3.9 or later. The first two work offline. Run each of the last three separately. Each prints a loopback endpoint and waits up to 120 seconds for one connection.
4. Select **TCP → Client**, set **Host** to `127.0.0.1`, enter the printed **Port**, then select **Connect**. No transmission is required. Count RX rows only. If QCCOM waits to reconnect after the server closes, select **Stop reconnecting** before starting the next test and entering its new port. To discard old fragments, disable and re-enable **Split by frame format**.

```sh
python3 frame_gap.py
python3 frame_gap.py --csv > my-trace.csv
python3 frame_gap.py --serve whole --port 0
python3 frame_gap.py --serve late --port 0
python3 frame_gap.py --serve bad --port 0
```

`whole` sends both frames in one write. `late` waits about 500 ms between bytes 7 and 8. `bad` changes only A’s checksum byte. TCP can combine or split writes. Several rows may appear at once when a new batch releases old bytes. Row timestamps cannot recover the original arrival gap. Use the offline replay for exact boundaries.

The [reference CSV](samples/frame/trace.csv) lists the **cumulative** RX rows and any remaining buffer after each batch, grouped by case and timeout. The exercise labels timed-out bytes as `PARTIAL` and bytes before the next header as `PREFIX`. Both are unchecked. `PENDING` is still buffered. `PASS` and `FAIL` refer to SUM8 with verification enabled. These are teaching labels.

Checks used extracts from [v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/src/logbuf.rs#L236-L257) and the [3.3.0 source snapshot](https://github.com/zenghi/Qccom/blob/73914ba2ef98812b6b8db83b0353577ca4b0795f/src/logbuf.rs#L410-L430), including [frame extraction](https://github.com/zenghi/Qccom/blob/73914ba2ef98812b6b8db83b0353577ca4b0795f/src/logbuf.rs#L544-L600) and [SUM8](https://github.com/zenghi/Qccom/blob/73914ba2ef98812b6b8db83b0353577ca4b0795f/src/checksum.rs#L47-L76). The offline model covers only these short examples. A Python client verified the loopback bytes. No desktop client or serial hardware was used.

[Serial guide](https://www.zenghi.com/qccom-guides/serial/en/xcom/) · [Trace requests in a log](05-log-context.md)
