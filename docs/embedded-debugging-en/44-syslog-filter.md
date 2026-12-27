# Two Syslog errors, three rows after filtering. Why?

[简体中文](../syslog-filter.zh-CN.md) · [Inspect each row](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog-en#ready) · [Download eight messages, parsed fields and a checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog.zip)

**Check the extra row for a missing level.** Record 8 is plain text without a priority (PRI) prefix. QCCOM shows a dash in the Level column. That row passes the level filter. Choosing ERR also keeps the more urgent EMERG, ALERT and CRIT levels.

## Narrow seven READY matches to two errors from one board

Press the default shortcut `Ctrl+Shift+B` and open **Toolbox → Servers & network → Syslog receiver**. With messages already in the list, use both **Level** and **Filter (host, program, text)**. Without a board, use the interactive lab above. The IDs below are line numbers in the [original sample](samples/syslog-filter/records.txt). Replace the entire search text at each step.

| Level | Search text | Count | Original IDs |
| --- | --- | ---: | --- |
| All | [READY](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog-en#text) | 7 | 1–6, 8 |
| ERR | [READY](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog-en#ready) | 3 | 2, 4, 8 |
| ERR | [node-7](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog-en#host) | 2 | 2, 4 |
| All | [ERR](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog-en#label) | 0 | None |

Row 8 takes its host from the sample sender address, `192.0.2.7`. Its program is blank. Its content is the full string `sensor[42]: READY`. Searching for `node-7` excludes it in this sample. A hostname can also appear in message text, so check the Host column on real logs.

QCCOM joins host, program and content with spaces, lowercases both strings and looks for a literal substring. Level and receipt time are outside that search. This explains the empty result for `ERR`. With Level set to All, try `sensor READY`. It spans two columns and matches rows 1 through 5. Search for [`[42]`](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog-en#pid) and only row 8 survives. The parser already removed the process IDs on rows 1 and 2.

**To reset the view, select All and erase the search text.** Clear removes every received record, including hidden rows, and keeps the filters.

## Same READY, different levels

```text
<134>Dec 27 16:00:00 node-7 sensor[42]: READY
<131>Dec 27 16:00:00 node-7 sensor[42]: READY
```

Divide PRI by 8. The quotient gives the facility and the remainder gives the severity. Both messages use facility 16. The first has remainder 6 (INFO), the second 3 (ERR). Row 5 starts with `<14>`, also INFO but from facility 1. Keep the prefix when sharing a trace so others can check the level assigned by the sender.

Unzip the kit and run [filter_syslog.py](samples/syslog-filter/filter_syslog.py) from the sample directory with Python 3.8 or later. It checks the level and then the text against the fixed [parsed fields](samples/syslog-filter/results.tsv). Use `--why` to see the decision for every row.

```sh
python3 filter_syslog.py --level ERR --query READY --why
python3 filter_syslog.py --level ERR --query node-7
```

The [parser](https://github.com/zenghi/Qccom/blob/5a59eb282c9158d5380df1cc830719b9dba84b92/src/toolbox/syslog.rs#L71-L137) and [filter](https://github.com/zenghi/Qccom/blob/5a59eb282c9158d5380df1cc830719b9dba84b92/src/app/toolbox2.rs#L441-L475) were checked against [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) and the [v3.6.0 prerelease](https://github.com/zenghi/Qccom/releases/tag/v3.6.0). The lab and script show one filter pass. In headless egui tests, selecting EMERG reverted to All on the next frame. Tests used synthetic messages in memory without starting a listener or desktop package. For an empty receive list, see the [UDP receiver checks](https://www.zenghi.com/qccom-guides/network/en/tcp-udp/#start). The Syslog receiver itself sends no echo.
