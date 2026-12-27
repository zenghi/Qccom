# Both ends of the scope range read 1.5 V. Is there still ripple?

[简体中文](../pwm-ripple.zh-CN.md) · English · [Solver data](samples/pwm-ripple/ripple.csv) · [Scope readings](samples/pwm-ripple/scope.csv)

**There can be.** In one steady-state replay at 10 kHz, CH2 read `1.5 V–1.5 V` with no frequency label. The stored trace still spanned 8.01 mV before formatting. Check the square wave frequency on CH1 first, then inspect the filtered output on CH2.

Raise the frequency from 100 Hz to 10 kHz while keeping a 0–5 V drive and 30% duty. The mean stays close to 1.5 V while peak-to-peak ripple changes by a factor of about 98.

![Each trace shows one period. The 100 Hz trace charges and discharges visibly. The 10 kHz output barely moves around 1.5 V.](samples/pwm-ripple/ripple.svg)

## Read the two channels in C5

1. Open **Toolbox → Circuits & wiring** and load [C5, the PWM and RC filter example](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/assets/circuit/examples.txt#L487-L495). Check G1 at 1 kHz and 30% duty, R1 at 10 kΩ and C1 at 1 µF. The example starts powered on. CH1 follows G1.OUT and CH2 follows R1.2. This revision also places CH3 at the grounded end of the capacitor.
2. In the scope below the canvas, select voltage and turn off **Trigger** and **Freeze**. Start at 500 µs/div for 1 kHz. Let the output settle, then freeze it. Ten divisions cover five cycles. The [channel label](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuitview/scope.rs#L144-L192) shows the current reading, then the range and sometimes the frequency. Subtract the CH2 minimum from its maximum for an approximate peak-to-peak reading.
3. Release **Freeze** before each change. Change only the generator frequency and use 5 ms/div at 100 Hz or 50 µs/div at 10 kHz. Wait until the new trace fills the window. Voltage channels share a vertical scale, so a few millivolts can look flat beside a 5 V pulse. The midpoint of the limits can also differ from the time average.

## Compare the predictions

These figures come from a standalone fixed-step experiment with the QCCOM solver using 4,000 steps per period. The graph normalizes each period to 100% on the horizontal axis. The mean uses equally spaced samples over one period.

| Frequency | Period | High time | CH2 range | CH2 mean | Peak to peak |
| --- | ---: | ---: | ---: | ---: | ---: |
| 100 Hz | 10 ms | 3 ms | 1.0202–2.0472 V | 1.5000 V | 1026.97 mV |
| 1 kHz | 1 ms | 0.3 ms | 1.4481–1.5525 V | 1.5000 V | 104.46 mV |
| 10 kHz | 0.1 ms | 0.03 ms | 1.4947–1.5052 V | 1.5000 V | 10.45 mV |

In steady state, the ideal capacitor gains no net charge over a whole period. The series resistor therefore has zero mean voltage drop. The ideal mean is 5 × 30% = 1.5 V. Higher frequency leaves less time for charging and discharging in each period. The ripple in the first row is about 98 times that in the last.

## Three readings from the same waveform

Take the 10 kΩ, 10 kHz case. Replay twelve copies of the steady-state cycle, starting 10% into the period. Inspect the last five cycles.

| Where to look | Reading | What happened |
| --- | --- | --- |
| All [solver steps](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuit/solver.rs#L383-L397) | 10.452684 mV | Peak to peak over 4,000 steps per period |
| [Stored CH2 trace](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuit/sim.rs#L174-L193) | 8.005738 mV | For changes under 2 mV and intervals under 2 ms, samples can be held back and local extrema can be missed |
| [Formatted range](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuitview/scope.rs#L35-L44) | 1.5 V–1.5 V | Both ends display the same number even with nonzero ripple |

In the [scope table](samples/pwm-ripple/scope.csv), filter for `R1_ohm=10000` and `Hz=10000`. Change only the starting phase, `offset_pct`, from 10 to 0. The stored span becomes 10.026693 mV and the label reads 1.49 V–1.5 V. The circuit is unchanged.

**Why is the frequency missing?** The [estimator](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuitview/scope.rs#L51-L78) checks the last second of trace data. It skips voltage swings below 50 mV and needs at least three upward crossings of the mid-level. Blank `CH2_Hz` cells mean no estimate was returned. Startup transients can affect that one-second window too.

**Why does the website use a different time constant?** Its [worked example](https://www.zenghi.com/qccom-guides/lab/en/circuit/#example) uses 1 kΩ × 1 µF = 1 ms. The C5 preset uses 10 kΩ, giving an external RC of 10 ms. At 1 kHz, changing only R1 to 1 kΩ gives 984.38 mV peak to peak in this experiment, still with a mean near 1.5 V.

[All twelve rows](samples/pwm-ripple/ripple.csv) include both resistors and two step sizes. The model includes generator output resistance and capacitor ESR. The Linux checks compiled the solver, trace storage, label formatting and frequency estimator in isolation. Desktop simulation uses adaptive steps. Scope sampling and startup transients may affect readings. No physical circuit or desktop session was tested.

[QCCOM Lab PWM cursors](https://qccom-lab.violetgoldfinch1.chatgpt.site/en#pwm) · [Scope manual](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/docs/USER_GUIDE.md#L746)

In the cursor exercise above, select `pwm_a`, keep A at 10 µs and set B to 110 µs. The rising edges are 100 µs apart, giving 10 kHz. The VCD sample uses 25% duty, while this C5 exercise uses 30%.
