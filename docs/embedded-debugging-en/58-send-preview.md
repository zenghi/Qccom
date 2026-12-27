# QCCOM counts five packets. Why does Preview show only four?

[简体中文](../send-preview.zh-CN.md) · English

Change the last line from `E` to `F`. Both previews say **5 packets · 15 bytes**, down to the same visible HEX. Yet the receiver can see byte 13 change from `45` to `46`. Preview counts every nonempty packet and shows up to **24 bytes per packet for the first four packets**.

[Change line five](https://qccom-lab.violetgoldfinch1.chatgpt.site/send-preview-en#five-serial-crlf-lines) · [Split a UTF-8 character](https://qccom-lab.violetgoldfinch1.chatgpt.site/send-preview-en#bytes-serial-crlf-lines) · [Try an empty line](https://qccom-lab.violetgoldfinch1.chatgpt.site/send-preview-en#gap-serial-crlf-lines) · [Offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/send-preview.zip)

These steps follow the [master preview code](../../src/app/send_preview.rs#L12-L104) and the [v3.6.0 prerelease source](https://github.com/zenghi/Qccom/blob/de8721d6a72b2f88eaaaf0b79be8bdd64dfacfe0/src/app/send_preview.rs#L12-L104). The same menu was absent from the [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) source.

## Compare two previews without connecting a device

1. Use the [regular command bar](../../src/app.rs#L3589-L3703). Turn off Terminal, HEX and Repeat. Select Serial, UTF-8 and CRLF. Choose `¶` for multiline input and enable **Per line**. In a narrow window, look under **Send options** or **⋯** for Multiline input, Per line and Preview.
2. Paste the five lines below. Open **Preview**. You can leave Send and Ctrl+Enter alone.

   ```text
   A
   B
   C
   D
   E
   ```

3. Close Preview, replace the last line with `F` and reopen it. Both samples show `#1` through `#4` with `…` on a separate line. Turn off Per line and reopen Preview to see the difference. All 15 bytes now fit in a single packet.

| Last line | Per line | Packets | Total bytes | Visible bytes | Final three bytes prepared |
| --- | --- | ---: | ---: | ---: | --- |
| E | On | 5 | 15 | 12 | `45 0D 0A` |
| F | On | 5 | 15 | 12 | `46 0D 0A` |
| E | Off | 1 | 15 | 15 | `45 0D 0A` |
| F | Off | 1 | 15 | 15 | `46 0D 0A` |

All five lines contain text. For the same last letter, both modes prepare the same serial byte stream in this example. Grouping and timing may differ. Choose the mode your device protocol expects.

## An ellipsis inside a packet

Enable Per line again and enter these two lines. The first contains 23 digits followed by a Chinese character.

```text
12345678901234567890123中
B
```

The first packet has 28 bytes. Its preview stops at `E4 …`. The full encoding of 中 is `E4 B8 AD` followed here by `0D 0A`. The second packet `42 0D 0A` is entirely visible. You see 27 of the 31 bytes.

- Replace 中 with 井 (`E4 BA 95`). Both previews end the first sample at `E4`. Remove one preceding digit to reveal the difference between `B8` and `BA`.
- To see both kinds of ellipsis at once, replace A in the five-line example with just the 23 digits. Keep B through E. You now have five packets and 37 bytes. The first packet ends on screen with `0D …`, hiding `0A`. The separate `…` at the bottom hides all of `45 0D 0A`.

## What changes with empty lines or MQTT?

Enter A, a blank line and B, then add one final newline. Each `\n` in `A\n\nB\n` represents a real newline. Slashes below separate prepared packets.

| Transport | Joined | Per line |
| --- | --- | --- |
| Serial CRLF | `41 0D 0A 0D 0A 42 0D 0A` | `41 0D 0A` / `42 0D 0A` |
| MQTT | `41 0A 0A 42` | `41` / `42` |

With a line break present in multiline text, Per line skips whitespace-only lines and preserves spaces around other text. The [MQTT path](../../src/app.rs#L31-L67) hides the line-ending selector and adds no suffix. Joined lines still use LF between them. Check MQTT payloads one message at a time.

## Find the first difference in received bytes

Extract the kit or put [check_preview.py](samples/send-preview/check_preview.py), [inputs.tsv](samples/send-preview/inputs.tsv) and [cases.tsv](samples/send-preview/cases.tsv) together. Use Python 3.9+. The second command checks the original E sample. The third simulates receiving F instead.

```sh
python3 check_preview.py --check
python3 check_preview.py --hex "41 0D 0A 42 0D 0A 43 0D 0A 44 0D 0A 45 0D 0A"
python3 check_preview.py --hex "41 0D 0A 42 0D 0A 43 0D 0A 44 0D 0A 46 0D 0A"
```

The last command should report `offset 12: expected 45, got 46` and exit with a nonzero status. For your own run, paste only the isolated received HEX stream. Remove timestamps, direction labels and packet numbers. Preview alone cannot confirm delivery.

Tests covered the English and Chinese panels in headless mode and [QCCOM's packet preparation and send functions](../../src/app.rs#L1232-L1263). A reduced harness read back 48 cases over Linux pseudoterminals and 48 through a local MQTT broker at QoS 0 with Retain off. All four configured endings reduce to no suffix under MQTT. Tests excluded packaged builds, physical serial hardware and remote brokers.

[Short frame exercise](https://www.zenghi.com/qccom-guides/serial/en/xcom/#start) · [Compare UTF-8 and line endings](https://www.zenghi.com/qccom-guides/serial/en/sscom/#example)
