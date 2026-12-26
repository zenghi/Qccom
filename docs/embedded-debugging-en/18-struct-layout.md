# Why does a C struct with 7 bytes of fields take 12 bytes?

[简体中文](../struct-layout.zh-CN.md) · [Explore the bytes](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout-en#A-natural-le) · [Offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/struct-layout.zip)

You expect an ADC reading of **1234** and get **13398** from the same little-endian data. Find the two bytes QCCOM reads before you change either the alignment or the byte order.

## Locate the ADC field

Open **Toolbox → Data & protocols → Struct parser**. Replace the *entire* contents of **Struct definition** with the code below. The built-in example includes a `packed` attribute that would change the layout.

```c
typedef struct {
    uint8_t tag;
    uint32_t ticks;
    uint16_t adc;
} Sample;
```

1. Select `Sample`, choose **Little-endian** and turn **Pack everything** off. Paste sample A into **Data (HEX)**. All offsets here start at zero.

   ```text
   01 00 00 00 78 56 34 12 D2 04 00 00
   ```

2. In the [natural layout](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout-en#A-natural-le), `adc` occupies offsets 8 and 9. The input contains `D2 04`. The integer HEX column shows the decoded value, `0x04D2`, or 1234.
3. Turn on [Pack everything](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout-en#A-packed-le) without editing the bytes. Offsets 5 and 6 contain `56 34`, previously part of `ticks`. You get `0x3456`, or 13398, and a warning of “5 bytes extra”. Switch to [sample C](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout-en#C-packed-le), `01 78 56 34 12 D2 04`. The reading returns to 1234.
4. Restore A and turn packing off. Change only the byte order to [big-endian](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout-en#A-natural-be). The offsets stay at 8 and 9. The value becomes `0xD204`, or 53764.

## Find the five padding bytes

| Layout in this example | tag / ticks / adc offsets | sizeof | Full samples yielding 1, 305419896 and 1234 in little-endian order |
| --- | --- | ---: | --- |
| Natural | 0 / 4 / 8 | 12 | A, B |
| Alignment capped at 2 | 0 / 2 / 6 | 8 | [D](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout-en#D-pack2-le) |
| Pack everything | 0 / 1 / 5 | 7 | C |

The natural layout leaves offsets 1–3 free after `tag` so `ticks` can start at offset 4. The last field ends at offset 9. Two bytes of trailing padding at 10 and 11 align the next array element to a four-byte boundary. [Sample B](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout-en#B-natural-le) changes just those five padding bytes, preserving all three values. To try D, turn **Pack everything** off. Place `#pragma pack(push, 2)` on a separate line before the definition and `#pragma pack(pop)` after it.

## Which two missing bytes change the next record?

Keep the original `Sample` definition, remove the pragmas, turn global packing off and use little-endian order. Append this line, select `Pair` and find `[1]` under `items`. Expand it if needed.

```c
typedef struct { Sample items[2]; } Pair;
```

Paste these lines as one continuous input. The second element's `tag`, `ticks` and `adc` start at offsets 12, 16 and 20. Start each test from the full input.

```text
01 00 00 00 78 56 34 12 D2 04 00 00
02 00 00 00 DD CC BB AA BC 0A 00 00
```

| Edit | Bytes | Second tag | Second ticks | Second adc |
| --- | ---: | ---: | --- | ---: |
| Keep both lines | 24 | 2 | `0xAABBCCDD` | 2748 |
| Drop the trailing `00 00` bytes from line two | 22 | 2 | `0xAABBCCDD` | 2748 |
| Drop the trailing `00 00` bytes from line one | 22 | 0 | `0x0ABCAABB` | 0 |
| Move the trailing `00 00` bytes of line one to the end of line two | 24 | 0 | `0x0ABCAABB` | 0 |

The first ADC reads 1234 every time. Removing the first element's trailing padding moves the second tag byte `02` to offset 10. The parser still starts at 12. Adding zeros at the end leaves that offset error in place. [Compare the second records](https://qccom-lab.violetgoldfinch1.chatgpt.site/layout-en#pair).

Actual layouts depend on the target ABI, compiler and [packing settings](https://gcc.gnu.org/onlinedocs/gcc/Structure-Layout-Pragmas.html). Check `sizeof` and `offsetof` with the target toolchain. These examples deliberately assign padding bytes. Real padding can contain unspecified values. For a seven-byte wire format, encode each field explicitly using the protocol's widths and byte order.

## Reproduce offline

Run these commands in the [sample directory](samples/layout/). Python 3.9 or later uses only the standard library. The C probe reports the layout for the compiler and target you use.

```sh
python3 layout.py > single.csv
python3 pair.py --inputs > pair-inputs.csv
python3 pair.py > pair-values.csv
gcc -std=c11 -Wall -Wextra layout_probe.c -o layout_probe
./layout_probe
```

Compare the first output with the [36-row reference](samples/layout/expected.csv). A blank value means the field is incomplete. The two array files have 116 data rows each, matched by row. The four edits above correspond to `prefix-24`, `prefix-22`, `omit-first-tail` and `zeros-at-end` with natural alignment and little-endian order.

We checked the three layouts with GCC on Linux x86-64 and compiled the parser modules from [v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/structp.rs) and [a master snapshot](https://github.com/zenghi/Qccom/blob/b32970c0b2619ab3a37e61b3333ac23203ddd45c/src/toolbox/structp.rs#L843-L918) against synthetic data. Testing covered the parsers only. No hardware or desktop session was involved.

[Trace shifted offsets in a BIN file on zenghi.com](https://www.zenghi.com/qccom-guides/engineering/en/hex-compare/) · [Modbus word order](13-modbus-float.md)
