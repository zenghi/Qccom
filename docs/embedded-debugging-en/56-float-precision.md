# Two floats both show 1. Did the device return the same four bytes?

[简体中文](../float-precision.zh-CN.md) · English

The big-endian inputs `3F 80 00 00` and `3F 80 00 01` differ by one bit. Both show `1` in the QCCOM `float` row, and clicking either value copies the text `1`. **Keep the top HEX row to check a byte-for-byte echo. To spot the changed bit, compare `u32` in the same column.**

[Flip the low bit](https://qccom-lab.violetgoldfinch1.chatgpt.site/precision-en#be-3f800001) · [Find the rounding boundary](https://qccom-lab.violetgoldfinch1.chatgpt.site/precision-en#be-3f800005) · [Little-endian example](https://qccom-lab.violetgoldfinch1.chatgpt.site/precision-en#le-3f800001) · [Offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/precision.zip)

## Compare two readings

1. Open **Toolbox → Calculators → Data converter**. Select **HEX** under **Input**. Replace the entire input with `3F 80 00 00`. Check for **4 bytes**.
2. In **As numbers (from the first byte)**, read the **Big-endian** column on the right. Click the `float` and `u32` values in turn and record the copied text.
3. Replace the input with `3F 80 00 01`. Repeat the comparison. Paste one sample at a time. If you concatenate the two readings, both rows still use just the first four bytes.
4. For a little-endian device, try `01 00 80 3F` and read the middle column. Both byte orders appear side by side. The `u32` row interprets the same bytes as an unsigned integer, so you can compare the bit patterns directly.

| Big-endian HEX | u32 | Copied float label | Label encoded again as big-endian binary32 |
| --- | ---: | ---: | --- |
| `3F 7F FF FF` | 1065353215 | 1 | `3F 80 00 00` |
| `3F 80 00 00` | 1065353216 | 1 | `3F 80 00 00` |
| `3F 80 00 01` | 1065353217 | 1 | `3F 80 00 00` |
| `3F 80 00 04` | 1065353220 | 1 | `3F 80 00 00` |
| `3F 80 00 05` | 1065353221 | 1.000001 | `3F 80 00 08` |

The last row shows why a decimal point alone cannot preserve a reading. The table’s final column parses the displayed label as a single-precision number. To see the corresponding float rows for `1` in Number mode, enter `1.0`.

## Why exactly 13 patterns?

The exact value of `3F 80 00 01` is `1.00000011920928955078125`. Near 1 the [formatter](../../src/toolbox/conv.rs#L224-L249) rounds to six decimal places and strips trailing zeros and the decimal point. The spacing just below 1 is 2⁻²⁴. Just above 1 it doubles to 2⁻²³. Eight values below, four above and 1 itself all display as `1`. Those 13 bit patterns run from `3F 7F FF F8` through `3F 80 00 04`. Spacing changes elsewhere.

## Why does 1.0 put eight bytes in the send bar?

Choose **Number**. Replace the full input each time and compare the [main HEX row, extra float rows and numeric grid](../../src/app/toolbox.rs#L827-L893).

| Input | Main HEX row and send-bar text | Extra float BE row |
| --- | --- | --- |
| `1` | `01` | Absent |
| `1.0` | `00 00 00 00 00 00 F0 3F` | `3F 80 00 00` |
| `1e0` | `00 00 00 00 00 00 F0 3F` | Absent |
| `1.0000001` | `9B F2 D7 1A 00 00 F0 3F` | `3F 80 00 01` |

- `1` takes the integer path. Both `1.0` and `1e0` yield a little-endian double. Extra float rows require a decimal point and an input string that parses directly as a single-precision number.
- For `1.0`, the lower `float` row reads the first four zero bytes and shows `0`. The `double` row reads all eight bytes and shows `1` in the little-endian column.
- For a four-byte protocol, copy the appropriate `float BE` or `float LE` row, switch to HEX, **replace the entire input and check for 4 bytes**. Switching modes alone preserves the eight bytes. If you place the result in the send bar, check the destination session, HEX mode and byte order. You can finish this exercise without transmitting anything.

## Check the bytes offline

Save [check_float.py](samples/precision/check_float.py) and [rows.tsv](samples/precision/rows.tsv) together. Use Python 3.9 or later. On Windows, `py -3` also works.

```sh
python3 check_float.py --check
python3 check_float.py --hex "3F 80 00 01"
python3 check_float.py --order LE --hex "01 00 80 3F"
```

`--check` verifies 34 patterns in two byte orders, 68 rows in total. Both examples report `u32=1065353217 float=1` and `identical=false`. The separate [36 mode examples](samples/precision/numbers.tsv) use a dash for an absent or inapplicable field. Open the file in a text editor to preserve leading zeros.

Tests used the original converter at `9f9d31b` and the Chinese and English egui panels in a minimal harness. They checked copy commands, pasted input and send-bar text. They did not exercise packaged applications, the OS clipboard or a physical serial port.

[Serial plot guide](https://www.zenghi.com/qccom-guides/lab/en/serial-plot/#example) · [Recover raw HEX from a log](37-converter-input.md) · [Modbus register order](13-modbus-float.md)
