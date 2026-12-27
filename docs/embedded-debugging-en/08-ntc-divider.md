# Both circuits read 2048 at 25 °C. Which side is the NTC on?

[简体中文](../ntc-divider.zh-CN.md) · English

Swap the thermistor and fixed resistor in this voltage divider. At 25 °C both circuits give the same ADC code, 2048. **Check a second known temperature.** Raise the model temperature to 50 °C. The code drops to 1081 with the NTC connected to ground and rises to 3014 with the NTC connected to the supply.

[Try the interactive comparison](https://qccom-lab.violetgoldfinch1.chatgpt.site/ntc-en) · [Download the −20 to 100 °C reference table](samples/ntc/ntc-divider.csv)

![Both circuits measure the junction of the two resistors. The ADC code falls as temperature rises with the NTC to ground, and rises with the NTC to Vref.](samples/ntc/ntc-divider.svg)

Rs is the fixed resistor. R25 is the resistance of the NTC thermistor at 25 °C. You can do this exercise in software without wiring a board or heating a component.

## Compare the circuits in QCCOM

1. Press `Ctrl+Shift+B` to open the toolbox. Under **Calculators**, choose **ADC / NTC**. In the upper ADC section select 12 bits, set Vref to `3.3` V and leave **Input divider** blank.
2. In the NTC section turn off **Use R-T table**. Set R25 and **Series resistor** to `10000` Ω each and **B value** to `3950` K. The direction button shows the current setting. Click it to switch between **NTC to GND** and **NTC to Vref**.
3. In the NTC **Temperature** field, try `0`, `25` and `50`. Read the code on the same row. Switch the direction and repeat.

| Input temperature | NTC resistance | NTC to GND | NTC to Vref |
| --- | ---: | ---: | ---: |
| 0 °C | 33620.60 Ω | 3156 | 939 |
| 25 °C | 10000.00 Ω | 2048 | 2048 |
| 50 °C | 3588.18 Ω | 1081 | 3014 |

An NTC thermistor loses resistance as it warms. When it connects the sample point to ground, the voltage at that point falls. When it connects the sample point to the supply, the voltage rises.

## Decode the same reading twice

In the **NTC** section, enter `1081` in **Raw**. Switch the direction. You should see **50.01 °C** for NTC to GND and **3.58 °C** for NTC to Vref. The other Raw field in the upper ADC section calculates pin voltage. The NTC Temperature and Raw fields are independent. Editing one leaves the other input unchanged.

Now try `2048`. The results are 24.99 °C and 25.01 °C respectively. The maximum 12-bit code is 4095. Half of that is 2047.5, displayed as 2048. Feeding the rounded integer back into the model introduces a small difference. The display uses two decimal places. Actual measurement accuracy depends on the sensor and circuit.

## Check the lookup table

Set the lookup table range to −20 through 100 °C in steps of 1 °C. The generated C array starts at index 0. Index 45 corresponds to 25 °C and index 70 to 50 °C. Compare the values with the `to_GND_code` or `to_Vref_code` column in the CSV for the selected circuit. The voltage columns give the ideal divider voltages before ADC rounding.

This model uses the ADC reference voltage to power the divider. The ideal curves cross when **the NTC resistance equals Rs**. Here Rs equals R25. Changing the fixed resistor moves the crossing to a different temperature. On real boards, check the schematic, thermistor data, ADC input range and calibration before comparing the direction of change at two known temperatures.

[QCCOM toolbox manual](../USER_GUIDE.md#toolbox) · [Match a serial plot to raw samples](https://www.zenghi.com/qccom-guides/lab/en/serial-plot/)

[Why does a 4 V source read 3.2 V after adding a load?](26-adc-load.md)
