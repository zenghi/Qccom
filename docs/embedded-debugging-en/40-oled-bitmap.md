# Why did a single OLED pixel move within an 18-byte array?

[简体中文](../oled-bitmap.zh-CN.md) · [Toggle a pixel](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled-en#page-msb-dot) · [Download two PNGs, 32 reference arrays and a C11 exercise](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled.zip)

A 9 × 10 bitmap contains a single black pixel in the second column of the ninth row. Both page and column scans produce 18 bytes in QCCOM. The preview stays the same, but the only `0x80` moves from index 10 to index 3.

## Test the order in which your driver reads bytes

1. Unzip the kit. Open Toolbox with the default `Ctrl+Shift+B` shortcut. Under Display, select **Font & image to C → Image**. Choose [dot.png](samples/oled-bitmap/dot.png).
2. Turn off Keep aspect. Set 9 × 10, Mono and Threshold 128. Turn off Dither and Inverted. Choose MSB first. A black pixel now sets a bit.
3. Switch scan modes and read the **C array**. The top left is `(0, 0)`, the pixel is `(1, 8)` and array indices start at zero. Each result has exactly one nonzero byte.

| Scan mode | Bytes | Offset calculation | Nonzero byte |
| --- | ---: | --- | --- |
| [Page mode (OLED)](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled-en#page-msb-dot) | 18 | Page index 1 × 9 columns + column index 1 = 10 | `[10] = 0x80` |
| [Column by column](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled-en#cols-msb-dot) | 18 | Column index 1 × 2 pages + page index 1 = 3 | `[3] = 0x80` |
| Column, then page | 18 | Same as Column by column | `[3] = 0x80` |
| [Row by row](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled-en#rows-msb-dot) | 20 | Row index 8 × 2 bytes per row + 0 = 16 | `[16] = 0x40` |

Page mode writes all nine columns of the first eight rows before moving on to the remaining two rows. A column scan writes both pages of each column before advancing to the next column. A row scan pads every row to two bytes. Match the layout to the addressing mode your driver uses.

**Why test a point away from the corners?** With [only the top-left and bottom-right pixels](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled-en#page-msb-corners), page and column scans give identical arrays. Try [three.png](samples/oled-bitmap/three.png), which adds `(1, 8)`. The nonzero indices are now 0, 10 and 17 in [page mode](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled-en#page-msb-three) and 0, 3 and 17 in column mode. Download a raw BIN for each layout. Turn off Auto-align in [binary comparison](https://www.zenghi.com/qccom-guides/engineering/en/hex-compare/#start) to inspect the original offsets `0x03` and `0x0A`.

## Check bit order and inversion when the previews match

Return to the single dot in page mode with MSB first. Change one setting at a time.

- [Select LSB first](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled-en#page-lsb-dot). The byte at index 10 changes from `0x80` to `0x01`.
- [Keep MSB first and enable Inverted](https://qccom-lab.violetgoldfinch1.chatgpt.site/oled-en#page-msb-inv-dot). The `0x80` becomes `0x7F`. The other 17 bytes change from `0x00` to `0xFF`. This flips the padding bits on the last page too.

The [monochrome preview](https://github.com/zenghi/Qccom/blob/52bf4e8f602e5b831b89ef002572d48d154f6b0e/src/app/toolbox2.rs#L1521-L1538) shows the pixels before packing. The [exported comment](https://github.com/zenghi/Qccom/blob/52bf4e8f602e5b831b89ef002572d48d154f6b0e/src/app/toolbox2.rs#L1565-L1573) records dimensions, scan mode and bit order. Name the arrays `dot_normal` and `dot_inverted` to keep track of polarity.

Run `python3 check_oled.py` with Python 3.8+ in the extracted folder. The [checker](samples/oled-bitmap/check_oled.py) verifies both PNGs and [32 reference arrays](samples/oled-bitmap/expected.tsv). With a C11 compiler, run `cc -std=c11 check.c -o check` and then `./check` to compare the headers.

Tests covered PNG decoding through C array generation. The [encoder](https://github.com/zenghi/Qccom/blob/52bf4e8f602e5b831b89ef002572d48d154f6b0e/src/toolbox/bitmap.rs#L42-L86) matches [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) and [the v3.6.0 prerelease](https://github.com/zenghi/Qccom/releases/tag/v3.6.0). No desktop package or physical screen was tested.
