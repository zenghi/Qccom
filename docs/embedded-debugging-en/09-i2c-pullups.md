# Why can a third I²C pull-up make the line harder to pull low?

[简体中文](../i2c-pullups.zh-CN.md) · English · [Try the interactive lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/i2c-en) · [Download 216 cases](samples/i2c/pullups.csv)

Three boards share one SDA line. Each has a switchable 2.2 kΩ pull-up to the same 3.3 V supply. Keep the total line capacitance at 200 pF and the bus at 400 kHz. **Two pull-ups meet both limits.** A third speeds up the rising edge but increases the current needed to hold the line at 0.4 V from 2.64 mA to 3.95 mA. This exceeds the 3 mA assumed here.

![One pull-up misses the 300 ns rise time limit. Three require more than 3 mA. Two pass both checks. White ticks mark each limit.](samples/i2c/pullups.svg)

| Pull-ups enabled | Equivalent resistance | 30% to 70% rise | Sink current at 0.4 V | At 400 kHz |
| ---: | ---: | ---: | ---: | --- |
| 1 | 2200 Ω | 372.8 ns | 1.32 mA | Rise exceeds 300 ns |
| 2 | 1100 Ω | 186.4 ns | 2.64 mA | Meets both limits |
| 3 | 733.3 Ω | 124.3 ns | 3.95 mA | Current exceeds 3 mA |

## Check the range in QCCOM

1. Press `Ctrl+Shift+B` to open the [Toolbox](../USER_GUIDE.md#toolbox). Under **Calculators**, select **I2C pull-ups**. Enter `3.3` for Supply and **`200p`** for Bus capacitance. Choose **400 kHz**. The capacitance field uses farads. Without the `p`, the value `200` means 200 F.
2. Read **Min 966.667 Ω**, **Max 1.77 kΩ** and **Suggested 1.5 kΩ**. The suggestion is a single E24 resistor. For existing parallel pull-ups, compare their combined resistance with the limits. Two equal resistors in parallel give half the resistance, or 1.1 kΩ here. There is no need to add a 1.5 kΩ resistor to that pair.
3. Change only the speed to **100 kHz**. The rise time allowance increases to 1000 ns and the upper resistance limit becomes **5.901 kΩ**. One 2.2 kΩ resistor now works in this model. Three still need 3.95 mA because the supply and resistances have stayed the same.

QCCOM gives a range for one line. The [web lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/i2c-en) also calculates the parallel resistance, current and ideal rising edge. At fixed resistance and capacitance, changing the speed changes the timing limit while the curve stays the same.

## When the suggestion disappears

Go back to 400 kHz and try these capacitance values.

- **`360p`** leaves a narrow interval of about 966.7 to 983.5 Ω. The nearest E24 values are 910 Ω and 1 kΩ. Neither falls inside it.
- **`400p`** requires at most 885.2 Ω for rise time and at least 966.7 Ω for current. The limits no longer overlap. QCCOM suggests reducing speed or load.

Check the unrounded limits near a boundary. In the tested revisions, [E24 enumeration](https://github.com/zenghi/Qccom/blob/6f5444bdfcbee8bfb3db2e705c2c229cb6efd284/src/toolbox/hwcalc.rs#L36-L47) extends each bound by 0.1%. At `354.2p`, the calculated maximum is about 999.621 Ω, yet [the selection logic](https://github.com/zenghi/Qccom/blob/6f5444bdfcbee8bfb3db2e705c2c229cb6efd284/src/app/toolbox4.rs#L943-L958) still lists 1 kΩ. That candidate slightly exceeds the theoretical limit. The lab and CSV use 10 pF steps and strict bounds.

## Recalculate and check real hardware

For equal pull-ups on one line, `R = 2200 Ω / number enabled`. For unequal values, use `1/R = 1/R1 + 1/R2 + …`. With R in ohms and C in farads, `tr = 0.8473 × R × C` gives seconds. The current needed to hold the line low is `I = (3.3 V − 0.4 V) / R` in amperes. In the CSV, `rise_ok`, `sink_ok` and `range_exists` indicate whether each limit is met and whether the resistance interval exists. A 1 means yes and a 0 means no.

This exercise switches only the pull-ups. Adding or removing boards also changes capacitance. Check SDA and SCL separately and include any pull-ups on the host board. Verify sink capability, tolerances, leakage and measured waveforms before selecting parts. We checked calculations against source functions in QCCOM v1.9.7 and 6f5444b without measuring hardware.

[TI equations](https://www.ti.com/document-viewer/lit/html/SLVA689A/GUID-38B23BAF-3DD3-450C-BA84-15AFD996E5A4) · [TI worked example](https://www.ti.com/document-viewer/lit/html/SLVA689A/GUID-0F9C33EB-39A5-49B1-BEE8-D84AF11D4A5D) · [QCCOM calculation](https://github.com/zenghi/Qccom/blob/6f5444bdfcbee8bfb3db2e705c2c229cb6efd284/src/toolbox/hwcalc.rs#L404-L444) · [RC circuit lab](https://www.zenghi.com/qccom-guides/lab/en/circuit/)
