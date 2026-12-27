# Why does searching for 4F 4B in HEX view find a different row?

[简体中文](../log-views.zh-CN.md) · [Try the three views](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views-en#ok-hex-digits-digits) · [Download two originals, four copies and a checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views.zip)

If you expect a device to reply `OK`, search for `OK` even in HEX view. QCCOM searches the decoded message. The same `4F 4B` on screen could represent two bytes or five literal characters. Compare the three RX records in [trio.log](samples/log-views/trio.log).

| Time suffix | RX message | HEX display | Find `ok` | Find `4F 4B` |
| --- | --- | --- | --- | --- |
| .000 | `OK` | `4F 4B` | Yes | — |
| .100 | `4F 4B` | `34 46 20 34 42` | — | Yes |
| .200 | `OK!` | `4F 4B 21` | Yes | — |

## Search the original, then reopen a copy

1. Start on a blank offline debug page. Disable scripts, recording and auto-replies. Select UTF-8 before opening the file. Enable line numbers and clear all filters. Press Ctrl+O to open `trio.log` once. Count RX rows only and skip the `##` status.
2. Press Ctrl+F, find `4f 4b` and enable **Matches only**. In Full Workbench, switch between Text, HEX and Mixed under More → Display. Only .100 survives in all three. ASCII case is ignored. Spaces matter, so `4F4B` finds nothing. Use the timestamp to locate the hit when HEX shows no text highlight.
3. Search for `OK` instead. Keep .000 and .200. In HEX, click the .000 line number and Shift-click the .200 line number. Right-click and choose **Copy with timestamps**. Paste into a new UTF-8 file without a BOM. Return to the original and repeat in Mixed. Keep the original intact.
4. Open each copy on a fresh page in Text view. Clear the previous search before each test.

| Copy of two RX rows | First message | Find `OK` | Find `4F 4B` |
| --- | --- | ---: | ---: |
| [HEX](samples/log-views/trio-hex.log) | `4F 4B` | 0 | 2 |
| [Mixed](samples/log-views/trio-mixed.log) | `OK \| 4F 4B` | 2 | 2 |

[Reopen the HEX copy](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views-en#ok-hex-word-word). The five characters now form the message. Switch back to HEX and the first row reads `34 46 20 34 42`. The space accounts for `20`. The serial transmission has not changed. You are looking at a new file.

**Why is there still one hit for OK?** Open an identical copy named `ok-hex.log`. The `##` status contains the filename and can match the query. Use `trio-hex.log` to avoid this extra hit. To keep just the selected RX rows, select by line number and use Copy with timestamps. Plain whole-row Copy separates the Mixed columns with spaces. A [timestamped Mixed copy](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views-en#ok-mixed-word-pipe) adds a vertical bar. [Save log](34-filtered-copy.md) takes all visible rows, including any visible status.

## Can the same query switch rows?

The [official example](https://www.zenghi.com/qccom-guides/serial/en/sscom/#example) uses `中文`, six bytes in UTF-8. Our second simulated RX message spells out `E4 B8 AD E6 96 87`, seventeen bytes including five spaces. Open the [original](samples/log-views/pair-zh.log). **Clear the filter and select both RX rows** before copying as above. Find `E4 B8 AD`. The original matches row 2, the [HEX copy](samples/log-views/pair-zh-hex.log) matches row 1 and the [Mixed copy](samples/log-views/pair-zh-mixed.log) matches both.

[Switch views in the lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/log-views-en#zh-hex-all-digits) or paste each HEX copy message separately into the [byte decoder](https://qccom-lab.violetgoldfinch1.chatgpt.site/en#decode). Omit the date, time and RX tag. The UTF-8 column should show `中文` first and the literal text `E4 B8 AD E6 96 87` second.

## Check a copy locally

Unpack the kit and run [views.py](samples/log-views/views.py) with Python 3.8 or later. The second command checks timestamps, order and message content against the chosen view, then reports matching rows `[1, 2]` in the copy.

~~~sh
python3 views.py --check
python3 views.py --view hex --filter ok --find "4F 4B" trio.log trio-hex.log
~~~

The checker only reads local files. Use printable UTF-8 RX text in the sample format, up to 4 MiB per file and 8192 characters per line. ANSI controls, raw captures and status lines are outside its scope. Tests ran isolated log functions on Linux for v1.9.7, v3.6.0 and the revision below. They did not exercise the full desktop client or a device.

[Filter](https://github.com/zenghi/Qccom/blob/c66cffa876672e740ef96575ab86236afb360cd7/src/app.rs#L1743-L1759) · [Display](https://github.com/zenghi/Qccom/blob/c66cffa876672e740ef96575ab86236afb360cd7/src/app.rs#L2023-L2033) · [Format](https://github.com/zenghi/Qccom/blob/c66cffa876672e740ef96575ab86236afb360cd7/src/logbuf.rs#L144-L168) · [Reopen](https://github.com/zenghi/Qccom/blob/c66cffa876672e740ef96575ab86236afb360cd7/src/app/logx.rs#L385-L408)
