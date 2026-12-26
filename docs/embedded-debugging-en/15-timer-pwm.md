# Why do six exact 20 kHz timer settings give different PWM duty cycles?

[简体中文](../timer-pwm.zh-CN.md) · English

Ask for **20 kHz at 33.3% duty** with a 72 MHz timer clock. QCCOM finds six settings that all give a 50 µs period. The first two give **33.305556%** and **33.277778%** duty. The difference comes from how many whole timer counts fit into each pulse.

[Compare the six settings](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer-en#20000-16-33.3-1) · [Download the offline exercise](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer-pwm.zip)

![At 20 kHz, the first three choices divide the same period into 3600, 1800 and 1200 steps.](samples/timer/pwm-steps.svg)

## Find the values in QCCOM

1. Open **Toolbox → Calculators → Timer / PWM**. Leave **32-bit counter** off for a 16-bit counter.
2. Enter `72M` for **Timer clock** and `20k` for **Target frequency**. Both fields use Hz. Use the clock feeding the timer prescaler. Your CPU and timer clocks can differ.
3. Click the **Duty** value and type `33.3`. The field supplies the percent sign. Read **PSC**, **ARR** and **CCR** at the top. The small **33.31%** under CCR is the calculated duty rounded to two decimal places.
4. In **Other combinations**, start with the first row, which repeats the top choice. **Error** measures frequency error. To compare duty across rows, divide CCR by the number of steps and multiply by 100.

| Rank | PSC | ARR | Steps per period | CCR | Calculated duty |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 0 | 3599 | 3600 | 1199 | 33.305556% |
| 2 | 1 | 1799 | 1800 | 599 | 33.277778% |
| 3 | 2 | 1199 | 1200 | 400 | 33.333333% |

This exercise assumes edge-aligned up-counting PWM with the output active while the counter is below CCR. Each period takes `(PSC + 1) × (ARR + 1)` input clock ticks. Every row above uses 3600 ticks, so each gives `72,000,000 / 3600 = 20,000 Hz`.

The counter itself has `ARR + 1` steps. In row 1, 33.3% of 3600 steps is 1198.8, which rounds to 1199. In row 2, 33.3% of 1800 is 599.4, which rounds to 599. Try **50%** instead. All six step counts are even, so every row can split the period exactly in half.

## Would you choose row 1 or row 4 at 44.1 kHz?

Change **Target frequency** to `44100` and **Duty** to `50`. Keep the same 72 MHz clock and 16-bit counter.

The top result reads **44.091 kHz**, **−0.0212%** frequency error and **50.03%** under CCR. The table below uses extra digits from the sample CSV.

| Choice | PSC / ARR / CCR | Frequency | Frequency error | Duty |
| --- | --- | ---: | ---: | ---: |
| [Row 1](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer-en#44100-16-50-1) | 0 / 1632 / 817 | 44,090.631 Hz | −0.021245% | 50.030618% |
| [Row 4](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer-en#44100-16-50-4) | 1 / 815 / 408 | 44,117.647 Hz | +0.040016% | 50.000000% |

**Row 1 gets closer to 44.1 kHz.** Its 1633 steps split into 817 active and 816 inactive counts. **Row 4 gives equal high and low times** with 408 counts each. Choose it if the extra frequency error fits your timing budget. QCCOM ranks candidates by absolute frequency error, breaking ties in favor of more steps. Duty error does not affect the ranking.

## What happens to a 0.01% pulse?

[Try 0.01% at 20 kHz](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer-en#20000-16-0.01-1). This tests the limit of the counting model. You can click **Duty** and type `0.01` directly. The drag speed is separate from keyboard input precision. With 3600 steps, the target pulse takes just 0.36 count. CCR rounds to **0**, so the model gives **0.00%** duty. A single active count would give about **0.027778%**.

Now try `1k` with the same duty and counter width. Row 1 has 36,000 steps and CCR = 4. The displayed **0.01%** stands for **0.011111%**. Check the counts when a rounded percentage hides a difference that matters.

## Reproduce the numbers offline

Save [timer_pwm.py](samples/timer/timer_pwm.py) and [timer.csv](samples/timer/timer.csv) in one folder. Run these commands there with Python 3.9 or later. The script uses only the standard library.

```sh
python3 timer_pwm.py 20000 16 33.3
python3 timer_pwm.py 44100 16 50
python3 timer_pwm.py > reproduced.csv
```

The first two commands each print six choices. The last generates all 144 rows in the reference CSV across three frequencies, two counter widths and four target duties. Compare `err_pct` for frequency error and `actual_pct` for calculated duty.

These examples use the [QCCOM v1.9.7 calculator](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/hwcalc.rs#L363-L402) and the matching [3.3.0 calculation](https://github.com/zenghi/Qccom/blob/790cdd8fcf81507dcb8596aa6021bebdf6511e37/src/toolbox/hwcalc.rs#L363-L402), [display code](https://github.com/zenghi/Qccom/blob/790cdd8fcf81507dcb8596aa6021bebdf6511e37/src/app/toolbox4.rs#L853-L925) and [numeric input handling](https://github.com/emilk/egui/blob/0.31.1/crates/egui/src/widgets/drag_value.rs#L539-L581). The values come from source and simulation. No hardware was configured or measured. Check the timer clock tree, alignment mode and output polarity on your board before using these counts.

[Measure period and pulse width with VCD cursors](https://github.com/zenghi/Qccom/blob/master/docs/embedded-debugging-en/07-vcd-pwm.md) · [See PWM through an RC filter in QCCOM](https://www.zenghi.com/qccom-guides/lab/en/circuit/)
