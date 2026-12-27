# Why does a CSV temperature peak turn into a flat line?

[简体中文](../csv-columns.zh-CN.md) · [Move the peak](https://qccom-lab.violetgoldfinch1.chatgpt.site/columns-en#peak-200) · [Download three CSVs and a checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/columns.zip)

Read the **column name** in the legend. If it changed from `temp` to `reference`, the flat line at 25 belongs to the reference. Scroll to the end of the table to find the temperature reading of 60.

## Try three files

Unzip the kit. In QCCOM's Code view, choose **Open file** on the welcome screen or use the default shortcut `Ctrl+O`. Open each CSV separately. If you see Source, switch to Table. Each file has 201 synthetic readings. The `sample` column starts at 1 after the header. `NA` marks a missing temperature.

| File | Numeric temperatures in the first 200 | Default series | Min / max / mean of that series |
| --- | ---: | --- | --- |
| [A · peak-200.csv](samples/csv-columns/peak-200.csv) | 160 | temp | 20 / 60 / 20.25 |
| [B · peak-201.csv](samples/csv-columns/peak-201.csv) | 159 | reference | 25 / 25 / 25 |
| [C · late-peak.csv](samples/csv-columns/late-peak.csv) | 160 | temp | 20 / 60 / 20.2484 |

1. In A, click the `temp` header to hide the series. Click again to restore it.
2. [Open B](https://qccom-lab.violetgoldfinch1.chatgpt.site/columns-en#peak-201). Only the last two temperature cells trade places. Both files have 159 readings of 20, one of 60 and 41 missing temperatures. Both temperature means are 20.25. In B, only 79.5% of the first 200 temperatures parse as numbers. Clicking `temp` has no effect.
3. [Open C](https://qccom-lab.violetgoldfinch1.chatgpt.site/columns-en#late-peak). This changes just one cell in B, restoring sample 160 from `NA` to 20. The column now reaches 80% and becomes the default again. The 60 at sample 201 contributes to the mean, `(160 × 20 + 60) / 161 ≈ 20.2484`.

## Check your own capture

- **Which columns can I select?** QCCOM checks the [first 200 data rows](https://github.com/zenghi/Qccom/blob/7595acb9cfe9eb0010b6872d6b0c323baf500cfc/src/viewer/csv.rs#L72-L108), or all rows in a shorter file. Four numbers in five rows just qualify. Blank lines are skipped. A row with a sample number and an empty temperature still counts toward the denominator.
- **Which column opens first?** The search starts at column two and stops at the first qualifying column. You can [click the first header](https://github.com/zenghi/Qccom/blob/7595acb9cfe9eb0010b6872d6b0c323baf500cfc/src/viewer/csv.rs#L142-L176) if it qualifies. Up to four series can be active. Deselect one to make room for another.
- **What goes into the mean?** [All parseable readings in the selected column](https://github.com/zenghi/Qccom/blob/7595acb9cfe9eb0010b6872d6b0c323baf500cfc/src/viewer/csv.rs#L213-L222) count. Keep the original file. Check delimiters, units and missing values. Filling gaps with zeros changes the statistics. For serial captures, [check the spike against the raw log](https://www.zenghi.com/qccom-guides/lab/en/serial-plot/#start).

Run `python3 check_csv.py --check` with Python 3.8+ in the extracted folder. The [checker](samples/csv-columns/check_csv.py) only verifies these three fixtures. The viewer logic was checked against [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7), [the v3.6.0 prerelease](https://github.com/zenghi/Qccom/releases/tag/v3.6.0) and the linked commit. Header clicks were tested in headless egui. The Windows and Linux desktop packages were not run.
