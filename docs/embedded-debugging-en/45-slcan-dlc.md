# Which 1122 belongs to the CAN payload?

[简体中文](../slcan-dlc.zh-CN.md) · [Inspect each line](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan-en#data) · [Download the eight lines, reference results and Python script](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan.zip)

**Read the first letter and the data length code (DLC).** All three serial lines end in the same four characters. Only the first carries two data bytes.

```text
t12321122
t12301122
r12321122
```

## Find the boundary

These examples use SLCAN text for classic CAN. After a lowercase letter, read three hex digits for the ID. After an uppercase letter, read eight. The next digit is the DLC, from 0 through 8 in this exercise. A data frame (`t` or `T`) uses two hex digits per byte. A remote frame (`r` or `R`) requests a length in its DLC and carries no data.

| Serial line | Type and DLC | QCCOM Data column | Remaining characters |
| --- | --- | --- | --- |
| [t12321122](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan-en#data) | Data, 2 | `11 22` | None |
| [t12301122](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan-en#empty) | Data, 0 | Blank | `1122` |
| [r12321122](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan-en#remote) | Remote, 2 | `RTR` | `1122` |
| [t123211221A2B](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan-en#stamp) | Data, 2 | `11 22` | `1A2B` |

The last example includes a simulated four-digit timestamp. Change only the DLC from 2 to 4 and the four data bytes become `11 22 1A 2B`. QCCOM ignores characters beyond the data boundary. Re-encoding the decoded frame leaves them out. Length alone cannot identify a timestamp, so check the adapter settings and keep the original serial line.

## By ID shows only RTR. Where did the earlier bytes go?

Press the default shortcut `Ctrl+Shift+B` and open **Toolbox → Communication → CAN**. With records present, choose **Chronological** and look for earlier events with the same ID. Without an adapter, step through the [eight synthetic lines](samples/slcan-dlc/frames.txt) in the online lab. Line numbers refer to that file.

1. Lines 1 and 4 both carry `11 22`. Line 5 is a remote frame with the same standard ID. The latest value under **By ID** becomes `RTR`, with a count of 5.
2. [Line 6](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan-en#short) is just `t1232`. It declares two data bytes but provides neither. The decoder skips it. The preceding remote frame `r1232` is complete.
3. The extended ID `00000123` on line 7 starts a separate group despite having the same numeric value as standard ID `123`. [After line 8](https://qccom-lab.violetgoldfinch1.chatgpt.site/slcan-en#ext-rtr), the counters read `RX 7`, `TX 0` and `ID 2`. The two groups have counts of 5 and 2. Both show `RTR`. **Chronological** still shows `11 22` for lines 1, 4 and 7.

## Check offline

Unzip the kit and run [split_frame.py](samples/slcan-dlc/split_frame.py) from its directory with Python 3.8 or later. The first command checks the [reference values](samples/slcan-dlc/frames.tsv). The second changes just the DLC. The script checks the ID, DLC and character ranges more strictly than the original parser. It shows the unused characters without validating an adapter-specific protocol.

```sh
python3 split_frame.py
python3 split_frame.py t123211221A2B t123411221A2B
```

The [frame parser](https://github.com/zenghi/Qccom/blob/740f319fe92267e1281e7cef0217d128e2f582ee/src/toolbox/slcan.rs#L27-L86) and [list views](https://github.com/zenghi/Qccom/blob/740f319fe92267e1281e7cef0217d128e2f582ee/src/app/toolbox.rs#L1070-L1155) were checked against [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) and the [v3.6.0 prerelease](https://github.com/zenghi/Qccom/releases/tag/v3.6.0). Headless egui tests used synthetic input without a bus or desktop package. Chronological shows elapsed seconds on the host. For related examples, see [text and bytes](https://www.zenghi.com/qccom-guides/serial/en/xcom/#start) and [CAN periods by ID](17-can-period.md).
