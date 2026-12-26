# Which request got the first ACK after a timeout?

[简体中文](../log-context.zh-CN.md) · English

Request 42 times out. An `ack` appears 5 ms later. Can you report that request 42 received an acknowledgement after 5 ms? Use [QCCOM](https://www.zenghi.com/en/#download) to check eight synthetic log lines. You can leave the board disconnected.

## Open the sample

1. On [interleaved.txt](samples/serial/interleaved.txt), select **Download raw file**. Each line contains a message printed by the device. The PC received the text over RX. The word `send` describes an event on the device.
2. Start an empty debug session and switch to the log. If you see **Simple Serial**, open **Full Workbench**. Select UTF-8, Text and All levels. Show millisecond timestamps and disable other filters.
3. With the log in focus, press `Ctrl+O` and open the file once. Opening it again appends a second copy. Count only the RX lines from the sample. The numbers below refer to the original file, so ignore any extra system messages.

## Try three searches

Press `Ctrl+F` and enable **Matches only**. Replace the text in the **search box** each time. Keep the trailing comma in the final search. The separate Keywords field splits its input at commas.

| Search text | Lines in file | What you can see |
| --- | --- | --- |
| `timeout` | 3 | The timeout alone. This hides subsequent acknowledgements. |
| `req=42` | 1, 2, 3, 4, 5, 7 | Six lines, including both records for request 420. |
| `req=42,` | 1, 3, 5, 7 | Send, timeout, retry and acknowledgement for request 42. |

A comma marks the end of the ID in this sample. Check which delimiter your own logs use. If IDs repeat, narrow the capture to one connection and time window as well.

Keep `req=42,` and **Matches only** active. Choose `ERR` and only line 3 remains. Select All again to see all four. The counters on the level buttons count buffered messages by level, so count the matching rows separately.

## Check the timestamps

Turn off **Matches only**. Click back in the search box and press Enter to jump between matches. Compare lines 3, 4 and 7.

```text
2026-11-18 12:00:00.100 RX [ERROR] req=42,event=timeout
2026-11-18 12:00:00.105 RX [INFO] req=420,event=ack
2026-11-18 12:00:00.160 RX [INFO] req=42,event=ack
```

Line 4 acknowledges **420**. The acknowledgement for **42** appears **60 ms** after its timeout. A retry occurred in between. Without an ID for each attempt, either the original request or the retry could have produced this acknowledgement. To tell them apart, log the same attempt ID in the request and its acknowledgement at both ends.

To share the evidence, select lines 1 through 7, including the retry, and right-click **Copy with timestamps**. Redact credentials and device identifiers from real captures. Preserve timing and keep the request IDs distinguishable.

[Log controls](../USER_GUIDE.md#reading-the-log) · [Splitting serial recordings](https://www.zenghi.com/qccom-guides/serial/en/serial-log/)
