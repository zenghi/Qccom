# Two BIN files overlap by two bytes. Why does swapping them change just one?

[简体中文](../firmware-overlay.zh-CN.md) · [Interactive address map](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay-en#one) · [Four sample files and a Python checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay.zip)

**QCCOM counts addresses shared by both inputs.** The last file in the list wins at each shared address. Swapping two files changes a byte only where the inputs disagree.

| Address | 0x1000 | 0x1001 | 0x1002 | 0x1003 | 0x1004 | 0x1005 |
| --- | --- | --- | --- | --- | --- | --- |
| A.bin | 10 | 20 | 30 | **40** | — | — |
| B.bin | — | — | 30 | **41** | 50 | 60 |
| A then B | 10 | 20 | 30 | **41** | 50 | 60 |
| B then A | 10 | 20 | 30 | **40** | 50 | 60 |

A dash means no data. Both files cover `0x1002` and `0x1003`. The first byte stays `30`. Only the second depends on file order.

## Check the output panel in QCCOM

These synthetic four-byte files are for offline comparison. Never flash them. No board or file export is needed. You can also [edit B in the browser](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay-en#one).

1. Press `Ctrl+Shift+B` and choose **Firmware & chips → Firmware convert / merge**. Use **Add files…** to add A.bin first, then B.bin. Check both rows.
2. Set **Load at** to `0x1000` and `0x1002` respectively. Keep the `0x` prefix. Plain `1000` is decimal. Two empty fields place both files at zero and overlap all four bytes.
3. Under **Output**, select BIN. Leave **Range only** and **Split at** blank, set **Pad end to** to **None** and turn off **Fill gaps**. Check the overlap message under **Address map** and the CRC32 in the output panel. The upper bound in `1000–1006` is exclusive, giving six bytes.
4. In row two, click **Swap with the one above**, just left of **Remove**. Each file keeps its address. CRC32 changes from `05AFAF66` to `046DC551`. Both orders show a two-byte overlap. Uncheck B and only the four bytes of A remain. The message disappears.

Repeat with just A and one of the following files checked. Keep the same addresses. If you edit a file in place, click **Reload files**.

| Second input | Bytes | Addresses changed by swapping | A then B CRC32 | B then A CRC32 |
| --- | --- | --- | --- | --- |
| [B-same.bin](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay-en#same) | 30 40 50 60 | None | 046DC551 | 046DC551 |
| [B.bin](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay-en#one) | 30 41 50 60 | 0x1003 | 05AFAF66 | 046DC551 |
| [B-both.bin](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay-en#both) | 31 41 50 60 | 0x1002 and 0x1003 | BD13C803 | 046DC551 |

## Does a matching CRC32 mean matching addresses?

Use the original B.bin. Place it at [0x1004](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay-en#adjacent), then at [0x1005](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay-en#gap). Neither case overlaps. The first produces a single segment. The second leaves a gap at `0x1004`. With gap filling off, the panel computes CRC32 over segment bytes in address order. Addresses themselves are excluded. Both show eight bytes and `FCD7AB60`.

**Flat BIN export always fills gaps.** For the second case, [enable gap filling with FF](https://qccom-lab.violetgoldfinch1.chatgpt.site/overlay-en#ff) so the panel includes the extra byte too. Expect `10 20 30 40 FF 30 41 50 60`, nine bytes and CRC32 `A89A7F61`. Compare segment addresses, fill value and length when checking real files.

## Reproduce the numbers offline

Save [compare_overlay.py](samples/firmware-overlay/compare_overlay.py) and [cases.tsv](samples/firmware-overlay/cases.tsv) in one directory. Run these commands there with Python 3.8 or newer. Only the standard library is required. On Windows you can use `py -3` in place of `python3`.

```sh
python3 compare_overlay.py --check
python3 compare_overlay.py --b "31 40 50 60"
python3 compare_overlay.py --offset 5 --fill FF
```

The first checks 14 reference rows. In the second, swapping changes only `0x1002`. The third starts B five bytes after the start of A. Append `--samples fresh` to the first command to create A.bin and B.bin in a new directory. It stops if the directory already exists.

Checks covered in-memory merge and BIN output functions and headless tests of the English and Chinese panels. Windows and Linux release binaries and hardware were outside the test.

[Address parsing](../../src/toolbox/fw.rs#L88-L110) · [Output and padding](../../src/toolbox/fw.rs#L245-L273) · [Input list](../../src/app/toolbox3.rs#L291-L395) · [File offsets on zenghi.com](https://www.zenghi.com/qccom-guides/engineering/en/hex-compare/#start) · [BIN alignment](41-bin-alignment.md)
