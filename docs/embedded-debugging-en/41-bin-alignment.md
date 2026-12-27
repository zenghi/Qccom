# Both addresses say 0x16. Where is 55 in the left BIN?

[简体中文](../bin-alignment.zh-CN.md) · [Inspect each pair](https://qccom-lab.violetgoldfinch1.chatgpt.site/align-en#16-on-ab) · [Download three BINs, four difference lists and a checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/align.zip)

**Turn off Auto-align to check raw file offsets.** In these samples, `55` is at `0x15` on the left and `D5` is at `0x16` on the right. The aligned report can put both at `0x16`. Look for a leading `--` in the left row to see why the addresses differ by one.

## Move just the insertion

The three files are synthetic comparison data. No board or flashing is required. A is [baseline.bin](samples/bin-alignment/baseline.bin), 32 consecutive bytes from `40` through `5F` in hex. To make B, replace `55` with `D5`, then insert `E1` earlier in the file. The insertion offsets in the filenames are decimal and start at zero.

1. Open Compare with the default `Ctrl+Shift+M` shortcut. If a comparison is already open, click the plus icon for **New comparison**.
2. Select A on the left and [insert-15.bin](samples/bin-alignment/insert-15.bin) on the right. Choose **Hex**. Record the difference counts with **Auto-align** off and on. With it on, click **Copy difference list**.
3. Open another comparison with A on the left and [insert-16.bin](samples/bin-alignment/insert-16.bin) on the right. Compare the report lines for `55 → D5`.

| Insertion offset | Different bytes with alignment off | Different bytes with alignment on | Aligned report, left → right |
| --- | ---: | ---: | --- |
| [15, end of row 1](https://qccom-lab.violetgoldfinch1.chatgpt.site/align-en#15-on-ab) | 18 | 2 | `0x15 → 0x16` |
| [16, start of row 2](https://qccom-lab.violetgoldfinch1.chatgpt.site/align-en#16-on-ab) | 17 | 2 | `0x16 → 0x16` |

## Count the cells in row 2

QCCOM displays 16 cells per row. For insertion 16, the first cell of row 2 on the left is a gap paired with `E1` on the right. The gap occupies no space in the original file.

```text
Column    0  1  2  3  4  5  6  7
A        -- 50 51 52 53 54 55 56
B        E1 50 51 52 53 54 D5 56
```

The [row base](https://github.com/zenghi/Qccom/blob/150ae175f25f59b0e4791345c3a09da043b2d61b/src/compare/hexcmp.rs#L145-L157) is the first real offset on each side of that row. The [report](https://github.com/zenghi/Qccom/blob/150ae175f25f59b0e4791345c3a09da043b2d61b/src/compare/hexcmp.rs#L198-L233) adds the displayed column number. Here the left base is `0x10`. Adding 6 gives `0x16`. Only five actual bytes precede `55` in this row, so the file offset is `0x10 + 5 = 0x15`. For insertion 15, the gap stays on the previous row. The next left base is `0x0F` and adding 6 gives `0x15`.

[Turn off alignment](https://qccom-lab.violetgoldfinch1.chatgpt.site/align-en#16-off-ab). Check `53 54 55 56 57` in A and `53 54 D5 56 57` in B. If a sequence repeats, extend it in both directions until you can identify the matching region. Avoid subtracting one from every address. This exercise covers raw BIN files. Intel HEX and SREC use [address-based comparison](https://github.com/zenghi/Qccom/blob/150ae175f25f59b0e4791345c3a09da043b2d61b/src/compare/hexcmp.rs#L41-L65).

## Check a copied or exported list

[Copy difference list](https://github.com/zenghi/Qccom/blob/150ae175f25f59b0e4791345c3a09da043b2d61b/src/compareview/hex.rs#L76-L95) gives you the report body. The download icon, **Export difference list**, adds two local paths at the top. Review those lines and the bytes before sharing.

Run these commands with Python 3.8+ in the extracted folder. You can substitute a saved report in the second command. The [checker](samples/bin-alignment/check_alignment.py) recognizes only the 20 insertion points, two alignment settings and two directions in this lab. It reads the report locally and skips the optional path lines.

```sh
python3 check_alignment.py
python3 check_alignment.py 16-on-ab.txt
```

Try the [single-byte insertion guide](https://www.zenghi.com/qccom-guides/engineering/en/hex-compare/#start) for a smaller example. The comparison logic was checked against [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7), [the v3.6.0 prerelease](https://github.com/zenghi/Qccom/releases/tag/v3.6.0) and the linked commit. Headless egui tests used temporary output paths. They did not exercise the system file dialog or clipboard.
