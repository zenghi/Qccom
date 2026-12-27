# Why do 18 bytes and 9 bytes look the same in a QCCOM log?

[简体中文](../ansi-tabs.zh-CN.md) · [Toggle ANSI colors](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi-en#color-text-on-ok) · [Download four logs and the byte counter](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi.zip)

If the columns line up on screen but your spreadsheet cannot split the saved text on tabs, inspect **the original in HEX**. A tab is `09`. Four spaces are `20 20 20 20`. QCCOM displays both as four spaces in Text view. The saved text alone cannot distinguish the two.

Use the raw [source.log](samples/ansi-tabs/source.log) or download the kit. Copying from the rendered page can change control characters and whitespace. Each RX message reads `OK`, four spaces and `中文`. These counts exclude the timestamp, direction and line ending.

| Time suffix | Original message | Original bytes | Bytes in Text copy |
| --- | --- | ---: | ---: |
| .000 | Set green, OK, reset, tab, 中文 | 18 | 12 |
| .100 | OK, tab, 中文 | 9 | 12 |
| .200 | OK, four spaces, 中文 | 12 | 12 |

## Observe the color, then check the bytes

1. Start on a blank offline debug page with scripts, auto-replies and recording disabled. Clear searches and filters. In Full Workbench under More → Display, select UTF-8 and Text and turn off Level colors. Press Ctrl+O to open `source.log` once. Follow the three RX rows and ignore the `##` status.
2. Toggle ANSI colors and watch the first `OK` turn green. [Switch colors off](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi-en#color-text-off-ok). QCCOM still parses the escape sequences. If you searched for `OK`, clear the search or search for `中文` first. A search highlight can cover the green.
3. Switch to HEX. In the first row, `1B 5B 33 32 6D` sets green, `4F 4B` spells OK, `1B 5B 30 6D` resets the style and `09` is a tab. The last six bytes, `E4 B8 AD E6 96 87`, encode `中文` in the [official UTF-8 example](https://www.zenghi.com/qccom-guides/serial/en/sscom/#example). Saving as Text omits 9 bytes of styling and expands a one-byte tab to four spaces. That gives `18 − 9 + 3 = 12`.
4. Press Ctrl+F, find `OK` and enable **Matches only**. Confirm that just three RX rows remain. Starting from the original each time, save Text, HEX and Mixed with Ctrl+S to **separate new files**. Repeat with ANSI colors toggled. The files for each view match byte for byte across the two settings.

## Identify each row in the saved copy

Open one copy on a fresh page, switch to Text and search for each string below. The times identify matching RX messages. These are literal strings with spaces. Even in HEX view, [the search in the original uses the decoded message](35-log-views.md).

| Find | Original and [Text copy](samples/ansi-tabs/text.log) | [HEX copy](samples/ansi-tabs/hex.log) and [Mixed copy](samples/ansi-tabs/mixed.log) |
| --- | --- | --- |
| [`1B 5B`](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi-en#color-hex-on-sgr) | None | .000 |
| [`09`](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi-en#color-hex-on-byte) | None | .000 and .100 |
| [`4B 09`](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi-en#tab-hex-on-tab) | None | .100 |
| [`20 20 20 20`](https://qccom-lab.violetgoldfinch1.chatgpt.site/ansi-en#spaces-hex-on-space) | None | .200 |

Why does `4B 09` miss the first tab? A four-byte reset sits between K and the tab in the first row. Check the surrounding bytes when searching other files. Ordinary text may also contain the digits 09.

## Count locally

Unpack the kit and run the [checker](samples/ansi-tabs/inspect_rows.py) with Python 3.8 or later. The second command should reproduce [counts.csv](samples/ansi-tabs/counts.csv). The third reports three 12-byte messages with zeroes in both `esc` and `tab`.

~~~sh
python3 inspect_rows.py --check
python3 inspect_rows.py --count source.log
python3 inspect_rows.py --count text.log
~~~

The checker counts bytes stored in the file. The first message in the HEX copy occupies 53 bytes for 36 hex digits and 17 spaces. Printed `1B` takes two characters. The `esc` column counts actual `0x1B` bytes only. Files stay local and the checker prints no message bodies. Use RX, TX or RB records in the sample format with full dates, milliseconds and UTF-8 without BOM. Status lines (`##`) are skipped. Each line may contain up to 1 MiB including its ending. Discard partial output on error.

Tests used synthetic logs and isolated log functions on Linux for v1.9.7, v3.6.0 and the revision below. The full client, devices and raw binary captures were outside the test.

[Parser](https://github.com/zenghi/Qccom/blob/787fb9eedd4e837695667140aca9ea72ce6290a8/src/logbuf.rs#L640-L757) · [ANSI colors and search highlighting](https://github.com/zenghi/Qccom/blob/787fb9eedd4e837695667140aca9ea72ce6290a8/src/app.rs#L2049-L2099) · [File format](https://github.com/zenghi/Qccom/blob/787fb9eedd4e837695667140aca9ea72ce6290a8/src/logbuf.rs#L131-L168)
