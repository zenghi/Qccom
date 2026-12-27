# Two channels, one trace. Where did y go?

[简体中文](../plot-legend.zh-CN.md) · [Replay five lines](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend-en#rx-5-5-auto) · [Download logs, captures and checks](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend.zip)

Select **y** in the legend, then hide **x**. A flat line appears at 61. Hide both traces and export a [CSV snapshot](samples/plot-legend/rx-5s.csv). With all five pairs still in the window you get ten data rows, grouped by channel.

## Catch a one-sample dip

The [synthetic log](samples/plot-legend/all-rx.log) uses the delays around [retry 257](31-retry-backoff.md), spaced one second apart for replay. On line three x dips to 60. On line four it returns to 61. The final readings in the legend miss the dip.

1. Start a fresh offline session with automatic replies, scripts and recording off. Press Ctrl+Shift+W, leave the extraction regex empty and select a 30-second window.
2. Use **Replay log file** at 1× with `all-rx.log` and freeze the view promptly at the end. **Open log file** only displays the text. In narrow windows look under **+N** for y.
3. Choose **Save waveform → Export CSV**. Start each trial in a fresh session. Closing and reopening the plot retains history.

| Input | Visible by default | Data rows with all five lines in range |
| --- | --- | ---: |
| All RX | x | 10 |
| Line three set to [RB](samples/plot-legend/middle-rb.log) | x | 10 |
| Line three set to [TX](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend-en#tx-5-5-auto) or [##](samples/plot-legend/middle-system.log) | Neither | 8 |

[Replay](https://github.com/zenghi/Qccom/blob/02e87067975140f20ba6ebea4402a400ff90b004/src/app/logx.rs#L808-L823) feeds RX and RB to the plot. Skip line three and both channels stay at 61. Now try [four earlier readings](samples/plot-legend/with-history.log) from the [website exercise](https://www.zenghi.com/qccom-guides/lab/en/serial-plot/#example) before the five RX lines. [Keep just the final five pairs](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend-en#prior-9-4-auto). The CSV matches the all-RX snapshot byte for byte, yet y stays visible because it varied earlier. The two exercises deliberately reuse channel names.

## Remove timing variability with saved captures

In **Acquisition → File**, turn off **Load time interval**. Use **Open capture** for the [RX session](samples/plot-legend/rx-5s.qcap) and the [TX session](samples/plot-legend/tx-5s.qcap) in turn, exporting each to CSV. Check for ten and eight data rows. Now set the interval to 3–4 seconds and reopen each file. Both give the [same four rows](samples/plot-legend/rx-1s.csv). The only difference was at second two. Compare the samples here. Acquisition has its own display controls.

[Snapshot time](https://github.com/zenghi/Qccom/blob/02e87067975140f20ba6ebea4402a400ff90b004/src/app/plot.rs#L83-L100) starts at the left edge. [Freeze 125 ms later](https://qccom-lab.violetgoldfinch1.chatgpt.site/legend-en#rx-5-1-auto-125) and the one-second window contains just the two points at second four, both at relative time 0.875. Desktop replay uses processing time, so points near the boundary may differ.

Checked against master `02e8706` and the v3.6.0 prerelease. On v1.9.7 try replay and the legend, then use the web lab for exports. Run `python3 check.py --check` in the extracted kit with Python 3.8+. Selected Rust functions were compiled and tested in isolation. The full Windows and Linux applications were not run.
