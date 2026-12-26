# Why does QCCOM show a 16 ms CAN period after a 10 ms gap?

[简体中文](../can-period.zh-CN.md) · [Step through the frames](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-en#mixed-10) · [Download the offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-period.zip)

Open **Toolbox → Communication → CAN**. The **Chronological** view lists individual RX and TX events. In **By ID**, the **Period** column shows a smoothed interval between received frames in each group. An earlier long gap can still affect the reading.

## Find the four matching arrivals

Use the [ten synthetic records](samples/can/trace.csv) or the [interactive replay](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-en#mixed-10). Pick standard ID `123` and follow RX only. The sample uses host times in milliseconds. The desktop Chronological view shows seconds, so `0.060` corresponds to 60 ms here.

| Event | Host time | Gap since previous matching RX | Smoothed value | Period shown |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 0 ms | — | — | — |
| 3 | 10 ms | 10 ms | 10 ms | 10 ms |
| 7 | 60 ms | 50 ms | 18 ms | 18 ms |
| 10 | 70 ms | 10 ms | 16.4 ms | 16 ms |

![Standard ID 123 has three successive gaps of 10, 50 and 10 ms. The smoothed values are 10, 18 and 16.4 ms.](samples/can/period.svg)

The second arrival sets the period to the first gap. From the third arrival onward, use **0.8 × previous smoothed value + 0.2 × new gap**.

- At [event 7](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-en#mixed-7), the gap is 60 − 10 = 50 ms. The new value is 0.8 × 10 + 0.2 × 50 = 18 ms.
- At [event 10](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-en#mixed-10), the gap is 70 − 60 = 10 ms. The new value is 0.8 × 18 + 0.2 × 10 = 16.4 ms. QCCOM displays whole milliseconds and keeps 16.4 for the next calculation.

## Change one condition at a time

**Remove all TX events.** The original trace has 7 RX, 3 TX and 2 ID groups. Standard `123` and extended `00000123` have the same numeric ID but different formats, so each has its own statistics. The standard group has four arrivals, a latest data byte of `13` and a displayed period of 16 ms. The extended group arrives at 5, 35 and 65 ms and shows 30 ms. Standard `456` appears only on TX and has no summary row. [Replay RX only](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-en#rx-7) to check that both summaries stay the same.

**Continue at 10 ms intervals.** Append 12 standard RX frames, starting at 80 ms. At [event 21](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-en#steady-21) the smoothed period is about 10.549756 ms and the display reads 11 ms. At [event 22](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-en#steady-22) it reaches about 10.439805 ms and the display returns to 10 ms. Each update needs a new RX frame from this group.

**Distinguish an absent interval from zero.** Give three matching RX frames artificial timestamps of 0, 0 and 10 ms. The first has no previous arrival, so the display shows a dash. The [second](https://qccom-lab.violetgoldfinch1.chatgpt.site/can-en#zero-2) has a zero gap, shown as 0 ms. The third gives 0.8 × 0 + 0.2 × 10 = 2 ms. A gap of 0.49 ms also displays as 0 ms, so a zero reading alone cannot establish simultaneous arrival.

## Reproduce offline

Save [can_period.py](samples/can/can_period.py) and [trace.csv](samples/can/trace.csv) together. Run with Python 3.9 or later. No adapter is needed. The example script reads the CSV. The CAN debug panel has no import control for this exercise file.

```sh
python3 can_period.py
python3 can_period.py --case steady
python3 can_period.py --csv > my-steps.csv
```

The [reference CSV](samples/can/steps.csv) contains 42 snapshots across four scenarios. Each row shows the state after one event. For the standard group, `std_gap_ms` records the latest RX gap, `std_period_ms` shows the smoothed value to six decimal places and `std_display_ms` holds the displayed number. The extended group uses the `ext_` prefix. A zero count means that group has yet to appear.

## What can you infer about the device?

Both versions time arrivals on the host. Serial buffering, the adapter and OS scheduling can affect when the application processes frames. To investigate the device’s transmit timing, match frames against hardware timestamps or a separate capture. The Period column alone cannot establish that a transmission was missed.

Checks used the [v1.9.7 statistics code](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/slcan.rs#L132-L178), a [3.3.0 source snapshot](https://github.com/zenghi/Qccom/blob/5cc05121d51437fb3254b04021c2bfa5f834ddac/src/toolbox/slcan.rs#L135-L184), [display formatting](https://github.com/zenghi/Qccom/blob/5cc05121d51437fb3254b04021c2bfa5f834ddac/src/app/toolbox.rs#L1104-L1144) and simulated timestamps. No live bus, frame transmission or full desktop application was involved.

[Serial plots and sample timing](https://www.zenghi.com/qccom-guides/lab/en/serial-plot/) · [Partial frame timeouts and checksum failures](16-frame-gap.md)
