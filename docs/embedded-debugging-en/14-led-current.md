# Why does a 270 Ω LED resistor pass at nominal voltage and exceed 5 mA at the limits?

[简体中文](../led-current.zh-CN.md) · [Download the example](https://qccom-lab.violetgoldfinch1.chatgpt.site/led-current.zip)

A 270 Ω resistor gives **4.815 mA** at the nominal supply and LED forward voltage. At the high end of the supply range, the same part can allow **6.491 mA**. Try [270 Ω at ±5%](https://qccom-lab.violetgoldfinch1.chatgpt.site/led-en#270-5) and check which combination produces the peak.

## Reproduce the nominal result in QCCOM

Open **Toolbox → Calculators → Resistors → LED resistor**. Enter `3.3` for **Supply** and `2.0` for **LED Vf**. The **Current** field uses amperes, so enter `5m` for 5 mA. Use a lowercase `m`. Entering `5` alone means 5 A.

The **Calculated** value is (3.3 − 2.0) / 0.005 = **260 Ω**. **Use (E24)** gives **270 Ω**. QCCOM then calculates the current and resistor power at that value, about 4.815 mA and 6.259 mW. The “actual” current label refers to this nominal calculation.

## Check both ends of the current range

For this exercise, assume one LED and one series resistor. Let the supply vary from 3.135 to 3.465 V and the LED forward voltage from 1.8 to 2.2 V. Our target is **2.50–5.00 mA** across all combinations. These are illustrative limits. The model ignores driver and wiring voltage drops.

![Minimum and maximum LED current compared with the 2.50–5.00 mA target](samples/led/current-range.svg)

| Nominal resistor | Minimum | Maximum | Result |
| --- | ---: | ---: | --- |
| 270 Ω ±5% | 3.298 mA | 6.491 mA | Too high |
| 330 Ω ±5% | 2.698 mA | 5.311 mA | Too high |
| 360 Ω ±5% | 2.474 mA | 4.868 mA | Too low |
| 360 Ω ±1% | 2.572 mA | 4.672 mA | Within range |

[Try 360 Ω at ±5%](https://qccom-lab.violetgoldfinch1.chatgpt.site/led-en#360-5). At the lowest supply and highest forward voltage, the resistor can reach 378 Ω. Only 0.935 V remains across it, giving 2.474 mA. [Switch to ±1%](https://qccom-lab.violetgoldfinch1.chatgpt.site/led-en#360-1) to bring both extremes inside the target.

For nominal resistance R in ohms and fractional tolerance t, use millivolts to obtain milliamperes. For ±5%, t = 0.05.

```text
Imin = (3135 − 2200) / [R × (1 + t)]
Imax = (3465 − 1800) / [R × (1 − t)]

R ≥ (3465 − 1800) / [5.00 × (1 − t)]
R ≤ (3135 − 2200) / [2.50 × (1 + t)]
```

At ±5%, the allowed nominal range is approximately 350.526–356.190 Ω. It falls between consecutive E24 values of 330 and 360 Ω. At ±1%, the range widens to 336.364–370.297 Ω and includes **360 Ω**. Check the tolerance of the specific part separately from its nominal value.

## Verify all 48 cases offline

Save [led_current.py](samples/led/led_current.py) and run it with Python 3.9 or later. It uses only the standard library.

```sh
python3 led_current.py
python3 led_current.py 360 5
```

The first command prints a CSV header and 48 rows covering 24 E24 values from 100 to 910 Ω at two tolerances. Compare it with [current.csv](samples/led/current.csv). The second prints the eight combinations of supply, forward voltage and resistance endpoints for one case. A zero in `in_range` flags a failed combination.

This exercise uses the [QCCOM v1.9.7 calculator](https://github.com/zenghi/Qccom/blob/v1.9.7/src/app/toolbox4.rs#L645-L688) and [3.2.0 source formula](https://github.com/zenghi/Qccom/blob/48971610effadb5e3f996c4fd2f1e16e37e787bb/src/toolbox/hwcalc.rs#L175-L189). The tolerance sweep is a separate simulation. No board was measured. For a real design, verify forward voltage over current and temperature, driver limits and resistor power derating.

[Related QCCOM circuit simulation guide for PWM and RC filters](https://www.zenghi.com/qccom-guides/lab/en/circuit/)
