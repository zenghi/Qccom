# Why does QCCOM show 29 when I right-click 41 in a HEX log?

[简体中文](../converter-input.zh-CN.md) · [Change the selection](https://qccom-lab.violetgoldfinch1.chatgpt.site/converter-en#a-hex-none) · [Get the log and offline checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/converter.zip)

The letter `A` is byte `0x41`. Right-click its row in HEX view with nothing selected. The converter receives the two characters `41` and reads them as decimal 41, which is `29` in HEX. **Both results are one byte long. Check the value as well as the length.**

## Get the original bytes back

1. Right-click the original RX or TX row and choose **Copy as HEX**. This copies all raw bytes in that row. To keep just part of the row, take whole byte pairs from the copy. System rows lack this command.
2. Open **Data converter** in the toolbox. Choose **HEX** input first, focus the input field, press Ctrl+A and paste. Switching modes alone preserves the bytes already parsed, leaving `29` in this example.
3. Check for one byte, `41`. If the original message contains the characters `4` and `1`, expect two bytes, `34 31`. The result `29` on its own cannot identify the original message.

## Change only the selection

On a new offline debug page, disable scripts and automatic replies, clear filters and select UTF-8. Press Ctrl+O to open the original [rows.log](samples/converter-input/rows.log). All four RX messages are synthetic. No transmission is needed. Switch to HEX view. Clear old selections before each test. Make the selection below, right-click the same row and choose **Open with tool → Data converter**.

The table uses `␠` for a space and `↵` for a line feed. Neither symbol is literal input.

| Message and action | Passed to tool | Detected | Result in HEX |
| --- | --- | --- | --- |
| A, no selection or just the digits | `41` | Number | `29` |
| A, include the trailing space | `41␠` | HEX | `41` |
| A, click the line number | `41␠↵` | HEX | `41` |
| Z, no selection | `5A` | Text | `35 41` |
| Z, click the line number | `5A␠↵` | HEX | `5A` |
| OK, no selection | `4F␠4B` | HEX | `4F 4B` |
| The characters 41, no selection | `34␠31` | HEX | `34 31` |

For these unprefixed inputs, HEX detection requires at least one ordinary space and an even number of HEX digits after removing whitespace. The two bytes in `OK` already have a space between them in HEX view. Adding only a line feed to `5A` gives `35 41 0A`. Change the suffix in the [single-byte lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/converter-en#byte-5A-lf).

**Check the selection before right-clicking another row.** Click the line number for A, then right-click Z to open the converter. The selection takes priority and the result is still `41`. Select just the space after A's HEX digits and right-click Z instead. The tool falls back to the clicked row, giving `35 41`. In Mixed view, selecting a row can pass both the message and its HEX display. [Select the entire 41 row](https://qccom-lab.violetgoldfinch1.chatgpt.site/converter-en#digits-mixed-row) to see an extra `41` before the original bytes.

## Check offline

Unzip the kit or put [check.py](samples/converter-input/check.py), [cases.tsv](samples/converter-input/cases.tsv) and rows.log together. Use Python 3.8 or later with the standard library.

```sh
python3 check.py --check
python3 check.py --byte 5A
```

The script checks 48 same-row cases. In the table, `drag` selects the message alone, or the digits in HEX view. In Mixed view, `hex-only` selects just the HEX part. In either byte display, `hex-space` includes its final space. Both JSON columns use `\n` for an actual line feed.

Pass each uppercase pair from `00` through `FF` directly to the converter. It reads 100 as numbers and 156 as text. Only `00` through `09` happen to yield the intended byte. With a trailing space, all 256 parse as HEX. These counts apply only to these strings. For real logs, copy the bytes from the original.

The Rust conversion path was tested in isolation on v1.9.7, v3.6.0 and `056a278`. Menu and selection checks used code from `056a278` with headless egui pointer events. The Python model covers just these examples. The tests did not run full Windows or Linux packages or use serial hardware.

[Copy and menu code](https://github.com/zenghi/Qccom/blob/056a2787c3f4f9c3085d9f1aa7eb324654afe411/src/app.rs#L4571-L4601) · [Selection priority](https://github.com/zenghi/Qccom/blob/056a2787c3f4f9c3085d9f1aa7eb324654afe411/src/app.rs#L4720-L4724) · [Mode detection](https://github.com/zenghi/Qccom/blob/056a2787c3f4f9c3085d9f1aa7eb324654afe411/src/app/work.rs#L1610-L1641) · [Mode switching](https://github.com/zenghi/Qccom/blob/056a2787c3f4f9c3085d9f1aa7eb324654afe411/src/app/toolbox.rs#L798-L809) · [Preview bytes before sending](https://www.zenghi.com/qccom-guides/serial/en/xcom/#labentry)
