# Why does one PWM signal give readings of 40 kHz and 10 kHz?

[简体中文](../vcd-pwm.zh-CN.md) · English

Move the second cursor from a falling edge to the next rising edge and the reading changes from 40 kHz to 10 kHz. QCCOM shows the interval between the cursors, Δt, and its reciprocal. **To read the signal frequency directly, span one period between consecutive rising edges.** Consecutive falling edges work too.

[Try four cursor positions in your browser](https://qccom-lab.violetgoldfinch1.chatgpt.site/en#pwm) · [Download the two-channel VCD](samples/vcd/pwm-pair.vcd)

![Both synthetic PWM signals rise at 10, 110 and 210 microseconds. The upper trace stays high for 25 microseconds and the lower for 50.](samples/vcd/pwm-pair.svg)

The shaded region covers one period. Both synthetic traces rise together. The high pulses on the upper trace, `pwm_a`, end earlier than those on `pwm_b`.

## Measure the sample in QCCOM

1. Follow the VCD link above and select **Download raw file** on GitHub. Keep the `.vcd` extension. No board is required.
2. Press `Ctrl+Shift+B` to open the toolbox. Under **Data & protocols**, open **VCD waveforms** and choose `pwm-pair.vcd`.
3. With the file freshly opened, click the name `pwm_a` on the left. Press the right arrow key once to place cursor A at 10 µs. You can also left-click on the waveform to place A.
4. Keep A at 10 µs. Right-click to place B at each time below. Check the cursor labels. Mouse placement rounds to a time tick, so use the wheel to zoom in if you land a tick away.

| B time | Selected edge | Δt | 1 / Δt | Interval measured |
| --- | --- | ---: | ---: | --- |
| 35 µs | `pwm_a` falls | 25 µs | 40 kHz | High pulse on the first channel |
| 60 µs | `pwm_b` falls | 50 µs | 20 kHz | High pulse on the second channel |
| 110 µs | Both rise again | 100 µs | 10 kHz | One full period |
| 210 µs | Both rise for the third time | 200 µs | 5 kHz | Two full periods |

**What if the cursors span two cycles?** Divide the number of complete cycles by the total time. Here, 2 divided by 0.0002 seconds gives **10 kHz**. To cross-check, move A to 110 µs and leave B at 210 µs. Those adjacent rising edges are again 100 µs apart.

## Calculate duty cycle

Divide the high time by the period. For `pwm_a`, 25 ÷ 100 gives **25%**. For `pwm_b`, 50 ÷ 100 gives **50%**. The 40 kHz and 20 kHz readings reflect the different pulse widths. Both signals run at 10 kHz.

For a keyboard check, select `pwm_a` and press the right arrow key twice starting at 10 µs. A visits the falling edge at 35 µs before reaching the rising edge at 110 µs. B stays put. You can also inspect the file in a text editor. Its `$timescale 1 us $end` header sets one tick to 1 µs, so `#110` means 110 µs from the time origin.

[QCCOM toolbox manual](../USER_GUIDE.md#toolbox) · [See how an RC filter responds to PWM in a QCCOM circuit example](https://www.zenghi.com/qccom-guides/lab/en/circuit/)

[Check for ripple in C5 when the filtered PWM output looks flat](27-pwm-ripple.md)
