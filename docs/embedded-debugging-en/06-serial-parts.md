# Find a skipped counter in a split serial recording

[简体中文](../serial-parts.zh-CN.md) · English

One file ends at `seq=000199`. The next starts at `seq=000200`, then jumps to `seq=000202`. Checking just the two lines at the file boundary would miss the gap.

This exercise uses the counter from the [QCCOM recording guide](https://www.zenghi.com/qccom-guides/serial/en/serial-log/). Assume a single device increments its counter by one throughout a test run. Try five synthetic cases first, then check your own controlled recording.

## Try it without a board

Open [check_parts.py](samples/serial/check_parts.py) and select **Download raw file**. In that directory, run `py -3 check_parts.py --demo` on Windows or `python3 check_parts.py --demo` on Linux. It uses the Python 3.8+ standard library and builds the examples in memory.

Part A always contains 198 and 199. The script labels comparisons between files as `boundary` and comparisons inside a file as `within`. The label `B:2` means line 2 of part B.

| Counters in B | Result | Interpretation |
| --- | --- | --- |
| 200, 201 | `OK` | All four records are consecutive. |
| 201, 202 | `GAP (1 skipped)` | Counter 200 is absent at the boundary. |
| 199, 200 | `REPEAT` | Adjacent IDs match. Check whether the sender retried. |
| 0, 1 | `BACKWARD` | Check for a restart, counter wrap or files in the wrong order. |
| 200, 202 | `OK`, then `GAP (1 skipped)` | The gap is inside B. |

The last case prints these three lines. The first line describes just the boundary. The last one covers the entire run.

```text
boundary A:2 -> B:1  199 -> 200  OK
within B:1 -> B:2  200 -> 202  GAP (1 skipped)
RX records: 4 | discontinuities: 1
```

## Check a recording

1. Start with a new, empty directory. In QCCOM, choose **Text** view, set a size or duration limit in [Settings → Log](../USER_GUIDE.md#serial-recording-and-automatic-saving) and start recording. For a quick test, use a 1-minute duration and set the size limit to 0. Have your test source send just `seq=` and 1 to 10 decimal digits followed by a newline on each line. QCCOM adds the timestamp and direction. Keep sending until the next file contains RX records, then stop recording normally.
2. Confirm that the files belong to a single run. Replace the example filenames with the actual paths in recording order. The script reads local files line by line, independently of the display buffer. On Windows, replace `python3` with `py -3`.

```sh
python3 check_parts.py capture.log capture_002.log
```

A recorded line should look like this.

```text
2026-11-18 12:00:00.100 RX seq=000199
```

The script accepts LF and CRLF endings. It skips standard `TX`, `RB` and `##` lines. Every file needs at least one RX counter. An unfinished line, a line over 64 KiB, other RX content or an unreadable file produces `INCOMPLETE`. Keep the originals and check the format. The script leaves fragments unjoined.

For file checks, exit code `0` means every adjacent pair advanced by one, `1` flags discontinuities and `2` means the check could not finish. The output lists all boundaries and the first ten anomalies inside files. The total includes all anomalies. A completed `--demo` returns `0` even though it illustrates errors.

## Check file numbering separately

If the first file is `capture.log` and `capture_002.log` already exists, [this master revision](https://github.com/zenghi/Qccom/blob/2ab0cfbbb09db0d772f9d9188ed238ae2b908f38/src/record.rs#L81-L119) skips that name and tries `capture_003.log`. [The v1.9.7 rotation code](https://github.com/zenghi/Qccom/blob/v1.9.7/src/app.rs#L1255-L1276) can overwrite a file with the same name. An empty directory for each run keeps old parts out of the sample.

The check covers adjacent records only. Compare the first and last values and total with the sender's log to catch missing data at either end. To distinguish a restart from a wrap, keep a boot ID and counter width separately and check each continuous run on its own. A gap alone cannot identify where a record went missing. For reusable request IDs, try [filtering interleaved requests](https://qccom-lab.violetgoldfinch1.chatgpt.site/en#log).
