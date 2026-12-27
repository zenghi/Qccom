# Why does beta still change my QCCOM NTC export when the header says B=table?

[简体中文](../ntc-rt-table.zh-CN.md) · English

Change `50` to `50°C` in the example below and the ADC code at 50 °C drops from **1365** to **1081**. The C header still says `B=table` and both tables give 2048 at 25 °C. **Check the resistance at each endpoint, then check a known point in the middle of the array.**

[Try a temperature with units](https://qccom-lab.violetgoldfinch1.chatgpt.site/rt-table-en#broken-3950-5) · [Compare the original](https://qccom-lab.violetgoldfinch1.chatgpt.site/rt-table-en#plain-3950-5) · [Add a space](https://qccom-lab.violetgoldfinch1.chatgpt.site/rt-table-en#space-3950-5) · [Offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/rt-table.zip)

## Reproduce it with two synthetic readings

1. In **Toolbox → Calculators → ADC / NTC**, select 12 bits, 3.3 V and **NTC to GND**. Enter `10k` for both R25 and **Series resistor**. Turn off **Use R-T table** and set **B value** to `3950`. The panel hides that control when you enable the table.
2. Turn on **Use R-T table** and replace the contents with these two lines. Enter `0`, `25` and `50` in **Temperature** in turn. Expect 20 kΩ, 10 kΩ and 5 kΩ.

   ```text
   0, 20k
   50, 5k
   ```

3. Set **Lookup table** to 0 through 50 °C with a **Step** of 5 °C. Click **Copy** beside **C lookup table** or save as `ntc_table.h`. Look for `NTC_N` of 11 and read `ntc_adc` at indices 0, 5 and 10. A 10 °C step gives just six entries. Index 5 then means 50 °C and there is no entry for 25 °C.
4. Replace the second line with `50°C, 5k`. Export again. Turn off the table, change beta to `3435`, then turn the table back on with the same two lines. Compare the first and last entries in both exports.

| Input | Beta | 0 °C | 25 °C | 50 °C | Header |
| --- | --- | ---: | ---: | ---: | --- |
| Original, reversed, or with Ω attached to both values | Either | 2730 | 2048 | 1365 | `B=table` |
| Second line `50°C, 5k` or first line alone | 3950 | 3156 | 2048 | 1081 | `B=table` |
| Same as above | 3435 | 3037 | 2048 | 1191 | `B=table` |
| `0, 20kΩ` and `50, 5 kΩ` | Either | 2730 | 126 | 2 | `B=table` |
| Table off | 3950 | 3156 | 2048 | 1081 | `B=3950` |
| Table off | 3435 | 3037 | 2048 | 1191 | `B=3435` |

## Which field should I check?

- **Both endpoints move with beta.** The [parser](../../src/toolbox/hwcalc.rs#L263-L358) expects a number in the first field and skips the row with `50°C`. Below two valid rows the calculation uses beta. The header still follows the [checkbox](../../src/app/toolbox4.rs#L786-L847). With both rows valid, linear interpolation in ln(R) gives the geometric mean at the midpoint. That happens to equal R25 here.
- **Beta has no effect, yet the last code is near zero.** Spaces separate fields. In `50, 5 kΩ` the second field contains only `5`, meaning 5 Ω. Use `50, 5kΩ` or `50, 5000`. As a cross-check, enter `1365` as the raw ADC value. The original pair gives 50.00 °C. The split resistance gives 8.36 °C.
- **The endpoints agree but the middle looks wrong.** Insert `25, 12k` between the two original lines. Expect 2234 at 25 °C. Typing `25°C, 12k` leaves the endpoints unchanged but sends the middle code back to 2048. Pick an interior point from the manufacturer's table when checking your own data.

## Check the entire export locally

Extract the kit or place [check_ntc.py](samples/rt-table/check_ntc.py), [inputs.tsv](samples/rt-table/inputs.tsv) and [cases.tsv](samples/rt-table/cases.tsv) together. Use Python 3.9+. The second command checks the example with `50°C`, beta 3950 and a 5 °C step.

```sh
python3 check_ntc.py --check
python3 check_ntc.py --case broken-3950-5 --file ntc_table.h
```

The script recomputes 28 cases from the expected parsed values. It checks the first parameter line, three macros and the array in the unedited UTF-8 export, reporting the first differing index and temperature. Several inputs yield identical exports. Keep the original two columns and the beta setting with your file.

Tests used the [calculator source](../../src/toolbox/hwcalc.rs#L263-L358) and the English and Chinese panels in a headless harness. The [copy and save actions](../../src/app/toolbox2.rs#L1731-L1757) used a captured copy event and a temporary path in place of the file dialog. Tests excluded the OS clipboard, packaged apps and physical sensors. These synthetic readings are unsuitable for calibration.

[Check divider orientation](08-ntc-divider.md) · [Circuit exercises on the QCCOM website](https://www.zenghi.com/qccom-guides/lab/en/circuit/)
