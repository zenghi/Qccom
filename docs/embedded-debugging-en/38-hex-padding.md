# Two QCCOM tools both report two bytes. Why are the bytes different?

[简体中文](../hex-padding.zh-CN.md) · [Try 12 3](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding-en#right) · [Download 16 examples and the offline checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding.zip)

Paste `12 3` into Data converter and the HEX output is `01 23`. Paste it into Checksums and the calculation uses `12 03`. **Confirm the byte boundaries in the original log or protocol, then write two digits per byte.** A length of two cannot tell you which pair was intended.

![Data converter inserts a zero before the whole string. Checksums inserts a zero in the second group.](samples/hex-padding/grouping.svg)

## Reproduce it in the toolbox

Stay offline. Choose HEX in each tool before focusing the input field, pressing Ctrl+A and pasting. No transmission is needed. This exercise covers manual entry. See [automatic detection when opening a tool from the log](37-converter-input.md) for the right-click path.

1. Paste `12 3` into **Data converter**. Removing separators leaves `123`. An odd digit count adds one zero at the front of the entire string. Grouping the digits into pairs gives `01 23`.
2. Enable HEX in **Checksums** and paste `12 3`. This tool reads each group separately. The single digit `3` takes one byte. Look for two bytes, a CRC-16/MODBUS result of `0x114D` and little-endian bytes `4D 11`.
3. In Checksums, try `12 03` and then `01 23`. The first still gives `0x114D`. The second gives `0xF941`. The CRC distinguishes these two examples. For other data, verify the actual bytes as different inputs can share a CRC.

The Checksums input column shows the bytes used internally. The desktop tool displays the byte count and the calculated values.

| Manual input | Data converter | Checksums input | CRC-16/MODBUS |
| --- | --- | --- | --- |
| `1 2` | `12` | `01 02` | `E181` |
| `01 02` | `01 02` | `01 02` | `E181` |
| `1 23` | `01 23` | `01 23` | `F941` |
| `12 3` | `01 23` | `12 03` | `114D` |
| `1 02 3` | `10 23` | `01 02 03` | `6161` |
| `ABC` | `0A BC` | Invalid | — |

[Try single digits](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding-en#short). In Checksums, a group longer than two digits must have an even length. For example, `ABC` fails. Check the source before deciding between `0A BC` and `AB 0C`.

## Why does a CRC of CDC5 go on the wire as C5 CD?

Paste `01 03 00 00 00 0A` into the [CRC calculator on zenghi.com](https://www.zenghi.com/qccom-guides/engineering/en/crc/#labentry). The calculator requires complete byte pairs. Resolve any ambiguous grouping first.

- [Calculate over six bytes](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding-en#request) to get `0xCDC5`. A Modbus RTU trailer puts the low byte `C5` first, followed by `CD`.
- [Append C5 CD](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding-en#little) and recompute over all eight bytes. The result is `0x0000`. This checks the complete frame. Do not append two more zero bytes.
- [Append CD C5 instead](https://qccom-lab.violetgoldfinch1.chatgpt.site/padding-en#big) and the result becomes `0x0606`.

This trailer applies to Modbus RTU. Modbus TCP omits these two bytes. [Floating-point word order](13-modbus-float.md) concerns the order of two registers and needs a separate check.

## Check offline

Unzip the kit or put [compare_hex.py](samples/hex-padding/compare_hex.py) and [cases.tsv](samples/hex-padding/cases.tsv) together. Use Python 3.8 or later with the standard library.

```sh
python3 compare_hex.py --hex "12 3"
python3 compare_hex.py --check
```

Represent each byte with the fewest uppercase hex digits and use a single space between bytes. Of 65,536 ordered byte pairs, 256 have different lengths and 3,840 have equal lengths but different contents. With two digits per byte, all pairs agree. These counts apply only to the specified formats.

The checker covers common ASCII inputs up to 64 hex digits, 32 groups and 255 characters. The tests used isolated Rust code from v1.9.7, v3.6.0 and `6a172e3`. Headless egui paste events also exercised both editors from `6a172e3`. No full desktop build or serial hardware was used.

[Data converter parser](https://github.com/zenghi/Qccom/blob/6a172e3e46d4ed1df0f901d19d0fcd74dba0ed0b/src/toolbox/conv.rs#L85-L100) · [Checksums parser](https://github.com/zenghi/Qccom/blob/6a172e3e46d4ed1df0f901d19d0fcd74dba0ed0b/src/app.rs#L7931-L7952) · [Checksums UI](https://github.com/zenghi/Qccom/blob/6a172e3e46d4ed1df0f901d19d0fcd74dba0ed0b/src/app/toolbox2.rs#L967-L1020)
