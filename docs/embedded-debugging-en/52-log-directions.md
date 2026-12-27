# Why does one ADDR= match become four after copying a serial log?

[简体中文](../log-directions.zh-CN.md) · [Inspect each row](https://qccom-lab.violetgoldfinch1.chatgpt.site/directions-en#dated-hit-show) · [Six sample files and checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/directions.zip)

**To preserve direction, select whole rows in the line-number margin and right-click Copy with timestamps.** First make sure every row you need is visible. Plain Copy on whole rows keeps only the message bodies. In this example all four then load as primary RX.

## Reproduce it with two small files

1. Start with an empty buffer. Use Open log file on [dated.log](samples/directions/dated.log). Choose UTF-8 text, turn Echo TX on and leave timed replay off. Clear all filters for now.
2. In the line-number margin click the first file record and Shift-click the fourth. Skip the opening message. Right-click and try Copy, then Copy with timestamps. Paste each result into its own UTF-8 file without a BOM. Preserve spaces. The Ctrl+C shortcut follows the Include timestamps when copying preference.
3. Open each result in a fresh buffer. Select only the literal keyword tag `ADDR=`. Alternatively compare [plain.log](samples/directions/plain.log) with the original file. Toggle Echo TX after opening and watch row three.

These four synthetic messages share one body. `RX` identifies primary reception, `RB` port B, `TX` transmission and `##` a system message.

```text
2026-12-27 08:01:02.003 RX ADDR=abc
2026-12-27 08:01:02.003 RB ADDR=abc
2026-12-27 08:01:02.003 TX ADDR=abc
2026-12-27 08:01:02.003 ## ADDR=abc
```

| File source | Imported directions | Badge | Visible with TX | Visible without TX |
| --- | --- | ---: | ---: | ---: |
| Save these four rows or copy whole rows with timestamps | RX, RB, TX, ## | 1 | 5 | 4 |
| [Plain Copy on whole rows](https://qccom-lab.violetgoldfinch1.chatgpt.site/directions-en#plain-hit-hide) | All RX | 4 | 5 | 5 |
| [Select characters with time and marks](samples/directions/chars.log) | RX, RB, TX, ## | 1 | 5 | 4 |
| [Keep marks with time display off](samples/directions/marks.log) | RX, RB, TX, ## | 1 | 5 | 4 |
| [Edited control with bare codes](samples/directions/codes.log) | All RX | 4 | 5 | 5 |
| [Replace › with > and add a final LF](samples/directions/ascii.log) | RX, RX, RX, ## | 3 | 5 | 5 |

**Only matching primary RX rows add to the badge.** The visible total also includes an opening message. Try [changing all four bodies to idle](https://qccom-lab.violetgoldfinch1.chatgpt.site/directions-en#dated-idle-show). The badge reads zero. Port B, TX, the system row from the file and the opening message remain visible. Hiding TX before copying skips that row entirely. Restoring Echo TX later cannot recover it from the copy.

## Check Time delta when selecting characters

Both character examples span the first character of the first line through the end of the last line. Choose Copy with timestamps and turn Time delta off. The returned text has no final LF. With the clock visible, switch Time delta on and compare the third line below. The four records share a timestamp, so the delta is zero.

```text
08:01:02.003  TX › ADDR=abc
08:01:02.003  +   0ms TX › ADDR=abc
```

The reader skips the time of day and trailing spaces, then checks for a prefix. On the second line it encounters `+` first. The later `TX › ` becomes part of the body. The four-line character selection grows from 108 to 140 bytes. The reopened badge rises from 1 to 4. Copying whole rows with timestamps still produces 144 bytes with the directions intact.

## Check offline

Extract the kit and run the following beside [check_directions.py](samples/directions/check_directions.py) with Python 3.9+ and the standard library. The checker models only the fixed formats here. The `--save` option refuses to overwrite a file.

```sh
python3 check_directions.py --check
python3 check_directions.py --mode plain --tx hide
python3 check_directions.py --mode dated --body idle --save idle.log
```

The [24 reference views](samples/directions/results.tsv) combine six formats, two message bodies and both Echo TX states. A, B, T and S stand for RX, RB, TX and ## respectively. The four positions in `file_row_mask` cover the file rows only, with 1 for visible. The delta example was checked separately.

We checked excerpts from QCCOM `69647acc` for [selection](../../src/app.rs#L1850-L1918), [saved line format](../../src/logbuf.rs#L144-L168), [file parsing](../../src/app/logx.rs#L488-L535), [tag counts](../../src/app/log_tags.rs#L139-L148) and [direction filtering](../../src/app/log_tags.rs#L252-L263). Tests used synthetic files and a stand-in for UI layout. We did not run either desktop build or access a system clipboard or serial device.

[Official serial log guide](https://www.zenghi.com/qccom-guides/serial/en/serial-log/#start) · [Configure log tags](51-log-tags.md) · [Live RX and the final file row](https://qccom-lab.violetgoldfinch1.chatgpt.site/addr-en#lf-none)
