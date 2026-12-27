# A flat line at retry 257. Did the counter wrap?

[简体中文](../retry-backoff.zh-CN.md) · [Try the flat trace](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry-en#60-60-257) · [Raise the limit by one second](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry-en#60-61-257) · [Get the scripts and sample data](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry.zip)

**Yes, in the 8-bit wrapping mode.** QCCOM uses a counter of 0 at retry 1, 255 at retry 256 and 0 again at retry 257. With both the initial delay and the limit set to 60 seconds, the two modes draw identical flat traces. Increase just the limit to 61 seconds and exactly one of the 300 rows reveals the difference.

## Change one setting

1. In the [documented master revision](https://github.com/zenghi/Qccom/blob/079e91c6c0ebfe6e90ac42559632a2191320fcc1/docs/USER_GUIDE.md?plain=1#L189), open **AI → Retest**. In the [v3.6.0 prerelease](https://github.com/zenghi/Qccom/blob/de8721d6a72b2f88eaaaf0b79be8bdd64dfacfe0/docs/USER_GUIDE.md?plain=1#L322-L331), choose **+ → Local tools → Retest** in regular AI chat. The v1.9.7 source tree lacks this experiment. Use the web lab above for that release.
2. In a standalone Retest view, expand **Retry backoff lab**. **Reset** selects **Stop counting at the limit**. Choose **8-bit wrapping counter** and click `#257` to see retries 250–264. This is a local simulation. Leave the serial port disconnected and skip [Device replay](https://github.com/zenghi/Qccom/blob/079e91c6c0ebfe6e90ac42559632a2191320fcc1/src/app/studio/retest.rs#L1081-L1097).
3. Change **Initial interval** from 1 to 60 seconds. **Interval limit** rises automatically from 30 to 60 seconds. Both modes report a constant 60 seconds starting at retry 1.
4. Leave the start at 60 and raise only the limit to 61. The wrapping mode reports a drop to 60 seconds at retry 257. Switch to **Stop counting at the limit**. The delay stays at 61 seconds from retry 2. Choose **Copy results** and look for these rows.

~~~csv
attempt,wrapping_s,capped_s
256,61,61
257,60,61
258,61,61
~~~

This excerpt uses one-based retry numbers. Both delay columns are in seconds and both are copied regardless of the selected mode. In the web lab, select **One second**, open the CSV checker and paste the header and all 300 rows. Change 60 to 61 on row 257. The checker should flag `wrapping_s` and expect 60. The check runs locally and shared links omit the pasted text.

**Why doesn't setting the start back to 1 restore the defaults?** Lowering the start leaves the higher limit in place. Reset to restore 1 and 30, then select the wrapping mode again.

## When do the delays match again?

| Start / limit (s) | Wrapping at #257 (s) | Wrapping at #262 (s) | Back together | Gap across 300 delays |
| --- | ---: | ---: | --- | ---: |
| 60 / 60 | 60 | 60 | Always equal | 0 s |
| 60 / 61 | 60 | 61 | #258 | 1 s |
| 3 / 10 | 3 | 10 | #259 | 11 s |
| [1 / 30](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry-en#1-30-262) | 1 | 30 | #262 | 119 s |
| [1 / 3600](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry-en#1-3600-269) | 1 | 32 | #269 | 39,105 s |

With the defaults, the wrapping delays at retries 257–261 are 1, 2, 4, 8 and 16 seconds. The other column holds at 30. The total gap is `29 + 28 + 26 + 22 + 14 = 119` seconds. This sum covers simulated delays only. It excludes transmission time and says nothing about a device's reconnect policy.

## Turn the difference into two plot channels

Save [retry.py](samples/retry-backoff/retry.py), [cases.csv](samples/retry-backoff/cases.csv), [csv_to_plot.py](samples/retry-backoff/csv_to_plot.py) and [example.csv](samples/retry-backoff/example.csv) in the same directory. Use Python 3.8+ with the standard library.

~~~sh
python3 retry.py --start 60 --cap 61
python3 retry.py --check
python3 csv_to_plot.py example.csv
~~~

The last command prints five lines for attempts 255–259. The middle line reads `x:60,y:61`. All four neighbors read `x:61,y:61`. Following the [official plotting example](https://www.zenghi.com/qccom-guides/lab/en/serial-plot/#example), x and y name two channels. Here they carry the wrapping and capped delays. Consecutive lines represent consecutive attempts, with no fixed time step.

Tested on Linux against the isolated Rust [calculation](https://github.com/zenghi/Qccom/blob/079e91c6c0ebfe6e90ac42559632a2191320fcc1/src/app/studio/backoff.rs#L20-L53) and [copy expression](https://github.com/zenghi/Qccom/blob/079e91c6c0ebfe6e90ac42559632a2191320fcc1/src/app/studio/backoff.rs#L81-L95). Python agreed on all 214,230 valid integer pairs and reproduced eight complete exports byte for byte. The desktop application and real hardware were outside this test.
