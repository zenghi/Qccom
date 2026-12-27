# Why does a 100 ms gap turn into one second after saving a filtered log?

[简体中文](../filtered-copy.zh-CN.md) · [Interactive lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection-en#cycle-only-on-one) · [Logs and offline checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection.zip)

A colleague sends two records, `start` and `done`, one second apart. Your original window shows 100 ms beside `done`. Look for the intervening `poll`.

~~~text
2026-11-18 12:00:00.000 RX cycle=1 start
2026-11-18 12:00:00.900 TX poll
2026-11-18 12:00:01.000 RX Cycle=1 done
~~~

[Time delta](https://github.com/zenghi/Qccom/blob/affad989de1d596930870c4ecef7161233baa9e9/src/app.rs#L1963-L1967) uses the preceding record in the buffer. Even with TX hidden, the original view subtracts 900 from 1,000. When you reopen the two saved rows, `start` precedes `done`. The calculation becomes 1,000 minus zero. Both RX timestamps are unchanged.

## Select one row and save two

1. Start an empty offline debug session with automatic replies, scripts and recording off. Use UTF-8, Text and all levels. Enable **Line numbers**, **Time delta** and **Echo TX**. Clear any other filters. Use Ctrl+O **Open log file** on [three.log](samples/filtered-copy/three.log) once. Wait for three records plus the `##` status message.
2. Press Ctrl+F and search for `CYCLE=1`. Compare [highlighting alone](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection-en#cycle-find-on-one) with **Matches only**. Both RX messages match because this search ignores ASCII case.
3. With **Matches only** on, click the **line number** for `done`. Right-click and choose **Copy with timestamps**. Paste into a new text file. Compare the [single row](samples/filtered-copy/one.log). Dragging across text selects characters and may copy only part of a line.
4. Leave the selection in place. Once the list updates, press Ctrl+S **Save log** and choose **a new filename**. Compare the [two saved rows](samples/filtered-copy/two.log). Reopen them in a fresh session. Look for `+1.00s` beside `done`. The single-row copy has no preceding data record to compare.

[Whole-row copying](https://github.com/zenghi/Qccom/blob/affad989de1d596930870c4ecef7161233baa9e9/src/app.rs#L1850-L1868) keeps visible rows in the selection. [Save log](https://github.com/zenghi/Qccom/blob/affad989de1d596930870c4ecef7161233baa9e9/src/app.rs#L3387-L3416) and [Copy entire log](https://github.com/zenghi/Qccom/blob/affad989de1d596930870c4ecef7161233baa9e9/src/app/logx.rs#L1162-L1165) take the full visible list. To select the range in the table, click the line number for `start` and Shift-click the line number for `done`.

| Search for CYCLE=1 in three.log | Copy start through done | Save log | Reopened delta |
| --- | ---: | ---: | ---: |
| Highlight only, TX visible | 3 rows | 4 rows | 100 ms |
| [Highlight only, TX hidden](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection-en#cycle-find-off-span) | 2 rows | 3 rows | 1.00 s |
| [Matches only](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection-en#cycle-only-on-span) | 2 rows | 2 rows | 1.00 s |

The extra saved row in the first two cases is the status message. The message includes the filename, so try [searching for three.log](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection-en#name-only-on-all). The [search for RX](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection-en#rx-only-on-none) ignores the direction column. Saving with zero matches can create an empty file. Keep the original.

## Check similar sequence numbers

The [serial and MQTT exercise](https://www.zenghi.com/qccom-guides/network/en/mqtt-serial/#example) uses `seq=1042 temp_c=23.6`. We added 10420 to a [five-line example](samples/filtered-copy/node7.log). [Searching for seq=1042](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection-en#prefix-only-on-one) matches both. Include the next field with [seq=1042 temp_c=](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection-en#exact-only-on-one) to isolate this sample. These synthetic times do not measure device or network latency.

## Compare two files locally

Extract the kit and run the [checker](samples/filtered-copy/compare.py) with Python 3.8+. It reads the files and prints positions, directions, skipped counts and gaps without message bodies.

~~~sh
python3 compare.py --check
python3 compare.py three.log two.log
python3 compare.py node7.log match-copy.log
~~~

The second data row in the [reference table](samples/filtered-copy/expected.csv) points to source row three. One skipped record changes the gap from 100 to 1,000 ms. Each file must fit within 16 MiB. Use full dates, three millisecond digits and a fixed UTC offset. The second file must retain exact rows in their original order. Line endings may differ. Multiple possible positions are marked `ambiguous`. Newly added status messages prevent an ordered match. In that case, compare against a buffer snapshot that already includes them.

Checked in Text mode against master `affad98`, the v3.6.0 prerelease and stable v1.9.7. Selected Rust functions were compiled in isolation and tested with file writes and reads. Full Windows and Linux clients, the system clipboard and serial hardware were outside the test.
