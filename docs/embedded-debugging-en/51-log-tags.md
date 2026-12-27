# Why does QCCOM show three rows when the timeout badge says two?

[简体中文](../log-tags.zh-CN.md) · [Start at step 3](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags-en#3-timeout-show) · [Download the offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags.zip)

Open [step 4](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags-en#4-timeout-show) and turn off **Show TX**. Three rows become two, but the `timeout` badge stays at two. The badge counts completed, matching RX lines in the buffer. The view can also include a matching line still in progress and outgoing records.

## Why can a send appear to add one hit?

The example uses ordinary text with no gap splitting, protocol framing, extra filters or buffer eviction. `\r` means carriage return and `\n` means line feed. Keep `timeout` selected and Show TX enabled.

| Step | Data added to the log | Badge | Visible rows | What changed |
| --- | --- | ---: | ---: | --- |
| 1 | RX `TIMEOUT timeout port=2\n` | 1 | 1 | Two matches on one line add one hit. |
| 2 | RX `time` | 1 | 1 | The keyword is incomplete. |
| 3 | RX `out port=1\r` | 1 | 2 | The fragments spell `timeout`. A lone CR leaves the line open. |
| 4 | TX `timeout port=2` | 2 | 3 | Appending TX closes the previous RX line first. |

Replace the TX text in step 4 with `ping`. The badge still rises from one to two. Follow [record_tx](../../src/app.rs#L1227-L1230) into [push_line](../../src/logbuf.rs#L433-L442). It calls `close_open()` before appending TX. If step 3 ends with `\r\n` instead, the second RX hit arrives a step earlier.

At [step 6](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags-en#6-timeout-show), three completed matches, one open match and one TX record give five visible rows. Step 7 adds only LF. The badge goes from three to four while five rows remain visible. Step 8 appends another TX record. There is no open RX line this time, so the badge stays at four.

## Why does a search for port 2 include port 20?

1. Right-click a log filter in Debug, or open More → Filter by level → Customize log filters.
2. Choose Add, set Matches to Keywords and put `timeout` in the pattern field. Make a second filter for `port=2`. Enable Display and Show counts, then choose Apply. The Name field sets the label only.
3. Inspect [step 9 with port=2 selected](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags-en#9-port-hide). The text `port=20 ready` contains `port=2` too. For the space-separated fields here, add a Regular expression filter with `(?i)(^| )port=2( |$)`. It matches four lines instead of five. Change the boundaries for comma- or tab-separated fields.

At [step 10](https://qccom-lab.violetgoldfinch1.chatgpt.site/tags-en#10-all-hide), seven RX lines are complete. The two plain keywords match four and five lines, with three in common. The number of distinct matches is `4 + 5 − 3 = 6`. Even `no timeout` qualifies. Read the message before classifying a match as a failure.

## Reproduce the counts offline

Extract the kit and run the commands next to [check_tags.py](samples/log-tags/check_tags.py). Use Python 3.9+ with the standard library. On Windows try `py -3` in place of `python3`.

```sh
python3 check_tags.py --check
python3 check_tags.py --step 3
python3 check_tags.py --step 4
python3 check_tags.py --step 4 --hide-tx
python3 check_tags.py --step 9 --tag port --hide-tx
```

The [ten inputs](samples/log-tags/events.tsv) yield [60 reference views](samples/log-tags/views.tsv). `visible_ids` numbers rows from one in the unfiltered log. A single chunk can complete multiple lines. The script models only these short ASCII inputs. The TSV files are offline fixtures. No device or log import is required.

We checked excerpts of [line assembly](../../src/logbuf.rs#L368-L407), [badge counting](../../src/app/log_tags.rs#L119-L156) and [row visibility](../../src/app.rs#L1743-L1801) at `master` commit `ca1d0c0`. The [v3.6.0 prerelease](https://github.com/zenghi/Qccom/releases/tag/v3.6.0) includes this custom filter module. [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) lacks it. We did not run either desktop build or use a physical serial port. See the [QCCOM serial log guide](https://www.zenghi.com/qccom-guides/serial/en/serial-log/#start) for more on line boundaries.
