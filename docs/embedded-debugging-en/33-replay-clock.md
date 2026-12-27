# Why does a 200 ms gap show up as +0 ms at midnight?

[简体中文](../replay-clock.zh-CN.md) · [Time only](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock-en#short-2-1) · [Full dates](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock-en#dated-2-1) · [Eight logs and an offline checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock.zip)

If you see **+0 ms**, check whether the original log includes dates. When QCCOM parses these three lines on the same local day, it assigns all three the same date. Row two now appears to precede row one by almost a day.

~~~text
23:59:59.900  seq=000198
00:00:00.100  seq=000199
00:00:00.450  seq=000200
~~~

[Time delta](https://github.com/zenghi/Qccom/blob/754bb36cb8222a2f6aae658b64cdc9c3500df2e9/src/app.rs#L1963-L1967) compares adjacent records in the buffer and displays negative gaps as zero. [Replay](https://github.com/zenghi/Qccom/blob/754bb36cb8222a2f6aae658b64cdc9c3500df2e9/src/app/logx.rs#L427-L457) schedules each row relative to the first timestamp. Adding a day to the second offset of −86,399,800 ms puts the row at 200 ms.

## Compare row two in two files

Start a fresh offline session with scripts, automatic replies and recording off. In the sidebar, choose **More → Display → Time delta**. Use **Replay log file** at 1× on each file below. Look for `seq=000199` because a status message may precede the first record. **Open log file** only displays the text.

| Input | Row 2 delta | Row 3 delta | Scheduled offsets in ms |
| --- | ---: | ---: | --- |
| [Time only](samples/replay-clock/short.log) | +0 ms | +350 ms | 0, 200, 550 |
| [December 31 to January 1](samples/replay-clock/dated.log) | +200 ms | +350 ms | 0, 200, 550 |

[Set the speed to 2×](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock-en#dated-2-2). The ideal wait for the second row falls to 100 ms. Its delta in the dated log stays at +200 ms. Keep the original capture. When copying, select whole rows and include timestamps. Copying cannot recover dates that were already lost.

## When replay seems stuck

**Use the lab or the offline checker for the long delay below.** Set row one to `14:00:00.000` on the same date. Moving row two by one millisecond can change the wait by almost half a day.

| Row 2 | How far back? | Scheduled wait at 1× |
| --- | --- | ---: |
| [02:00:00.001](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock-en#less-2-1) | Under 12 hours | 0 ms |
| [02:00:00.000](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock-en#edge-2-1) | Exactly 12 hours | 0 ms |
| [01:59:59.999](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock-en#over-2-1) | One millisecond over | 43,199,999 ms |

When an offset falls more than 12 hours behind the **previous scheduled offset**, replay adds one day once. It then takes the later of the adjusted offset and the previous scheduled offset. This also applies to full dates. Check the file order in [this six-row log](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock-en#missing-6-1). Row four has no timestamp. Row five goes backwards. Both remain due at one second. Row six advances the schedule by only 250 ms despite a 1,050 ms gap between the last two timestamps.

## How much time is left at 75%?

Give the four sequence numbers in the [serial log exercise](https://www.zenghi.com/qccom-guides/serial/en/serial-log/#example) synthetic timestamps. Three rows are due by the first second. The last is due at four seconds. The [first file](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock-en#rollback-3-1) is 75% complete by bytes, with 114 of 152 consumed. [Lengthen only the last line](https://qccom-lab.violetgoldfinch1.chatgpt.site/clock-en#long-last-3-1) and progress drops to 50%, or 114 of 228 bytes. Both have three seconds left at 1×. These counts assume LF endings.

Master `754bb36` and the v3.6.0 prerelease [count bytes](https://github.com/zenghi/Qccom/blob/754bb36cb8222a2f6aae658b64cdc9c3500df2e9/src/app/logx.rs#L314-L317). The stable release v1.9.7 [counts rows](https://github.com/zenghi/Qccom/blob/bee8f86a5242a844a7f24499effbebb0876124b0/src/app/logx.rs#L157-L174), giving 3/4 in both cases. The older replay path handles source timestamps differently. Compare only the schedule and row progress there.

## Check a log locally

Run the [checker](samples/replay-clock/clock.py) with Python 3.8+ in the extracted directory. Substitute your own file path to print timing data, byte counts and rules without message bodies.

~~~sh
python3 clock.py --check
python3 clock.py --log short.log
python3 clock.py --log over.log
~~~

In the [reference table](samples/replay-clock/expected.csv), `delta_ms` is the nonnegative gap before display formatting, `at_ms` the scheduled offset and `step_ms` the increase from the preceding offset. Use one timestamp style per file with three millisecond digits. The checker assumes a fixed UTC offset and one parsing day. Missing adjacent times leave the delta blank. Tests used isolated Rust functions and a simulated clock. No full desktop client, DST transition or device was tested. Actual refresh timing may vary.
