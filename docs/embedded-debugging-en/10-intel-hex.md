# Why do four identical bytes produce eight differences in Intel HEX?

[简体中文](../intel-hex.zh-CN.md) · English · [Compare the addresses](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex-en#AD) · [Download all four samples](https://qccom-lab.violetgoldfinch1.chatgpt.site/intel-hex-samples.zip)

Two builds produce identical BIN files. Will the bytes land at the same addresses? Open [A.hex](samples/ihex/A.hex) and [D.hex](samples/ihex/D.hex). Both hold `DE AD BE EF`, but D puts the block 64 KiB higher. **Four addresses hold data only in A. Four more hold data only in D.**

![A begins at 0x08000010 and D at 0x08010010. Eight addresses differ. After separate BIN exports, zero offsets differ.](samples/ihex/address-map.svg)

## Reproduce it in QCCOM

These are synthetic files for offline comparison only. Do not flash them. You can also try each pair in the browser using the table below.

1. Extract the files and keep the `.hex` extension. Press the default shortcut `Ctrl+Shift+M` to open **Compare**. Use **Choose file** on the left and right to select A and D. Dropping both files can start the comparison automatically.
2. Under **Force mode**, select **Text**. The tab shows `T`. Only the first line differs. **Close that comparison tab** before selecting the same files again. Choose **Hex** and look for `0x` on the tab. QCCOM can reuse an open tab when the left and right paths match.
3. Select **Copy difference list**. Expect two four-byte runs starting at `0x08000010` and `0x08010010`. A `--` marks a missing byte on that side. An explicit `FF` is a stored byte. Addresses absent from both files contribute nothing to the count.
4. Open each HEX file in the code viewer and export it as BIN. Save the results as `A.bin` and `D.bin`. Compare the two new files. The difference count drops to zero. You can also [switch to BIN offsets online](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex-en#AD-bin).

## Change one thing at a time

| Pair | Change | HEX addresses that differ | BIN offsets that differ |
| --- | --- | ---: | ---: |
| [A / B](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex-en#AB) | [B.hex](samples/ihex/B.hex) splits the data into two records and puts the higher offset first | 0 | 0 |
| [A / C](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex-en#AC) | [C.hex](samples/ihex/C.hex) changes `BE` to `BF` at `0x08000012` | 1 | 1 |
| [A / D](https://qccom-lab.violetgoldfinch1.chatgpt.site/ihex-en#AD) | The block moves up by 64 KiB | 8 | 0 |

Read the first two lines of A to calculate the address.

```text
:020000040800F2
:04001000DEADBEEFB4
```

The type `04` record sets the upper 16 bits to `0800`. The type `00` data record supplies offset `0010`, so the first byte lands at `0x08000000 + 0x0010 = 0x08000010`. D changes the upper 16 bits to `0801`. In B, both records use the same upper bits and cover disjoint ranges, so reversing them preserves the address map. In C, the last checksum byte changes from `B4` to `B3`. It occupies no data address.

## What to keep with a build

Keep the original HEX to check placement. QCCOM starts each BIN export at that image’s lowest data address and fills internal gaps with `FF`. Each of these samples has a single contiguous block. If you share only the BIN, record its load address separately. Even when the HEX maps match, check parser errors, record checksums and the execution start address. All can change without changing the data map.

We checked the parsing, comparison and export logic from QCCOM [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) and [811a4b2](https://github.com/zenghi/Qccom/blob/811a4b23d660343d7e3127813516943a97c375de/src/compare/hexcmp.rs#L41-L88). The UI instructions come from the manual and source. We did not run the desktop UI or test a board.

[Record format](https://manpages.debian.org/bookworm/srecord/srec_intel.5.en.html#Extended_Linear_Address_Record) · [Comparison guide](https://github.com/zenghi/Qccom/blob/v1.9.7/docs/USER_GUIDE.md?plain=1#L584) · [Tab reuse](https://github.com/zenghi/Qccom/blob/811a4b23d660343d7e3127813516943a97c375de/src/compareview.rs#L219-L239) · [QCCOM website guide to a one-byte BIN insertion](https://www.zenghi.com/qccom-guides/engineering/en/hex-compare/)
