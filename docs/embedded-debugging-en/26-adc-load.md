# Why can a divider with 0% error turn 4 V into a 3.2 V reading?

[简体中文](../adc-load.zh-CN.md) · English · [Eight divider pairs](samples/adc-load/pairs.csv) · [ADC table](samples/adc-load/adc.csv)

**The 0% figure compares the unloaded output with the target.** Two 15 kΩ resistors divide a 4 V supply down to 2 V. Add a 30 kΩ resistor from the midpoint to ground and that node drops to 1.6 V. The source stays at 4 V. If you keep multiplying by two, you will infer 3.2 V.

Try this offline with two [QCCOM](https://github.com/zenghi/Qccom) calculators. The 30 kΩ load is a separate resistor in this example. Check the datasheet for the actual input characteristics of any ADC you use.

![With no load, two 15 kΩ resistors split 4 V equally. A 30 kΩ load reduces the effective lower resistance to 10 kΩ, changing the ADC code from 2730 to 2184.](samples/adc-load/divider.svg)

## 1. Find the first unloaded pair

In **Toolbox → Calculators → Resistors → Divider**, set Input to `4`, Target output to `2`, Resistor range to `10k` through `20k` and select `E24`. The [divider calculator in this revision](https://github.com/zenghi/Qccom/blob/6a801024eb5dd85915bf49ce11a085ad438db1ad/src/toolbox/hwcalc.rs#L135-L166) lists two 15 kΩ resistors first. The output is 2.0000 V with +0.00% error and 133.333 µA of current.

[All eight pairs](samples/adc-load/pairs.csv) have equal upper and lower arms. With no extra load they all produce 2 V. For equal errors this version favors combined resistance near 30 kΩ. The current shown here is for the two unloaded series resistors.

## 2. Change just one field

In **Toolbox → Calculators → ADC / NTC**, use the ADC section at the top. Set Bits to `12` and Vref to `3`. R1 is the upper arm and R2 the lower arm. For the last two rows keep Raw at 2184 and change only R2 from `15k` to `10k`.

| Case | Raw | R1 | R2 | Pin voltage | Measured voltage | 1 LSB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| No load | 2730 | 15k | 15k | 2.0000 V | 4.0000 V | 1.465 mV |
| Loaded, original factor | 2184 | 15k | 15k | 1.6000 V | 3.2000 V | 1.465 mV |
| Loaded, effective lower arm | 2184 | 15k | 10k | 1.6000 V | 4.0000 V | 1.832 mV |

**The pin stays at 1.6000 V** for both entries of 2184. The input voltage inferred from it changes. The 1 LSB field is scaled to the input. Clear both resistor fields and the same code still gives 1.6000 V at the pin, with 732.601 µV per step.

**Try the adjacent codes.** Keep R1 at `15k` and R2 at `10k`. Enter `2183`, `2184` and `2185` in turn. [Measured voltage](https://github.com/zenghi/Qccom/blob/6a801024eb5dd85915bf49ce11a085ad438db1ad/src/app/toolbox4.rs#L768-L781) reads 3.9982, 4.0000 and 4.0018 V. Look up the same codes and resistors in the [ADC table](samples/adc-load/adc.csv). With both resistor fields empty, the table leaves measured voltage blank.

## 3. Check the 20% discrepancy

- The effective lower arm is `15 × 30 / (15 + 30) = 10 kΩ`. Enter this equivalent value in the calculator. The model still contains the 15 kΩ and 30 kΩ resistors in parallel.
- The node voltage is `4 × 10 / (15 + 10) = 1.6 V`. QCCOM uses 4095 as the 12-bit endpoint, so `1.6 / 3 × 4095 = 2184`.
- The original factor is 2 and the loaded factor is 2.5. The original factor gives a relative error of `(3.2 − 4) / 4 = −20%`.

**Try another pair.** With the same load, would two 10 kΩ or two 20 kΩ resistors keep the midpoint closer to 2 V? The last and sixth rows of the [divider table](samples/adc-load/pairs.csv) give about 1.7143 V and 1.5000 V respectively. Their unloaded currents are 200 µA and 100 µA. Lower resistor values reduce the effect of this load at the cost of higher unloaded current.

### Reading the divider table

The first six columns show QCCOM’s unloaded ranking and results. The last five are calculations for this exercise with a 30 kΩ load. They give the effective lower resistance, pin voltage, nearest code and two source estimates using the original and effective ratios. The calculations use the unrounded effective resistance. For codes exactly halfway between integers this exercise picks the even integer. With two 20 kΩ resistors the pin sees 1.5 V, so 2047.5 rounds to 2048. The corrected estimate is **4.0010 V**. Check the converter datasheet for the actual transfer characteristic.

### Does a code of 2184 prove the load is 30 kΩ?

Return to the 15 kΩ pair. For an external load of `L` ohms, the unrounded code is `2730 × L / (7500 + L)` in this model. Setting it between 2183.5 and 2184.5 gives **69 whole-ohm solutions from 29,966 Ω to 30,034 Ω**. Try the values just outside that interval. At 29,965 Ω the code is 2183 and at 30,035 Ω it is 2185. One reading only narrows the load to a range.

This ideal DC model omits resistor tolerances, reference error, input leakage and sampling capacitor settling. We compiled and checked the calculator logic on Linux. No desktop UI, hardware or physical ADC was tested.

### Change the reference voltage

Enter `2184` in the [NTC lookup](https://qccom-lab.violetgoldfinch1.chatgpt.site/ntc-en#inverse). This is a different circuit with a 12-bit converter, a 3.3 V supply and reference, a 10 kΩ fixed resistor and a thermistor with R25 = 10 kΩ and B = 3950 K. First calculate the pin voltage, `2184 / 4095 × 3.3 = 1.7600 V`. The page shows 22.02 °C with the thermistor tied to ground and 28.04 °C with it tied to the supply. Those temperatures apply only to this thermistor model.

To explore how voltage changes over time with a capacitor, try the [RC time constant example](https://www.zenghi.com/qccom-guides/lab/en/circuit/#example).

[QCCOM user guide](https://github.com/zenghi/Qccom/blob/6a801024eb5dd85915bf49ce11a085ad438db1ad/docs/USER_GUIDE.md#L823-L824)
