# Why does 4K75 read as 4.8 kΩ with four bands?

[简体中文](../resistor-bands.zh-CN.md) · [Compare the two resistors](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands-en#4K75) · [Download 34 examples and the offline checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands.zip)

`4K75` means 4750 Ω. With two significant digits, 47.5 rounds to 48. Multiply by 100 Ω and you get **4800 Ω**. A fifth band makes room for a third digit, so you can encode **4750 Ω** exactly.

## Toggle one setting

Press the default shortcut `Ctrl+Shift+B` to open QCCOM's Toolbox. Under **Calculators**, open **Resistors** and select **Color bands**. Enter `4K75` in **Value**. Turn **5 bands** off, then on. Read the digits from the left. The next-to-last stripe gives the multiplier and the last gives the tolerance.

| Mode | Left to right | Digits × multiplier | Interval for this example |
| --- | --- | --- | --- |
| Four bands | Yellow · Gray · Red · Gold | 48 × 100 Ω | 4800 Ω ±5%, or 4560 to 5040 Ω |
| Five bands | Yellow · Violet · Green · Brown · Brown | 475 × 10 Ω | 4750 Ω ±1%, or 4702.5 to 4797.5 Ω |

**Why two brown stripes?** The first multiplies 475 by 10. The second means ±1%. Try [4R7](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands-en#4R7) with four bands. Its two gold stripes mean ×0.1 and ±5%, in that order.

## Three separate checks

- **Rounding** is relative to the input. The four-band value is 50 Ω higher, about 1.053%. Both [4k704](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands-en#4k704) and [4k705](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands-en#4k705) give 4700 Ω with four bands. Only the second triggers a notice. The [display logic](https://github.com/zenghi/Qccom/blob/e511183dc5b794853de41e00eca0267748e4d805/src/app/toolbox4.rs#L691-L737) checks for a relative difference greater than 0.1%.
- **Tolerance** applies to the nominal value encoded by the bands. A hypothetical 4700 Ω falls inside the first interval and 2.5 Ω below the second. At 4790 Ω both intervals fit. A reading alone cannot identify the tolerance band. Check the markings and datasheet, and consider meter uncertainty, temperature and parallel paths when measuring.
- **Preferred values** require a separate lookup. QCCOM's [E96 table](https://github.com/zenghi/Qccom/blob/e511183dc5b794853de41e00eca0267748e4d805/src/toolbox/hwcalc.rs#L14-L19) includes 4750 Ω. The rounded 4800 Ω appears in neither its E24 nor its E96 table.

## Decode the colors

Save [bands.tsv](samples/resistor-bands/bands.tsv) and [read_bands.py](samples/resistor-bands/read_bands.py) together. Use Python 3.8 or later. The checker decodes each color sequence and compares your reading in ohms with both endpoints included. Omit all arguments to see the 34 examples.

```sh
python3 read_bands.py 4K75 --reading 4700
python3 read_bands.py 4K75 --reading 4790
```

The interval check is a companion exercise. QCCOM's [band calculation](https://github.com/zenghi/Qccom/blob/e511183dc5b794853de41e00eca0267748e4d805/src/toolbox/hwcalc.rs#L208-L225) matches in the sources for [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) and the [v3.6.0 prerelease](https://github.com/zenghi/Qccom/releases/tag/v3.6.0). Headless egui checks covered the interface. Desktop packages and physical parts were outside the test.

Next, [calculate LED current at the tolerance limits](14-led-current.md) or change resistance in the [circuit lab on zenghi.com](https://www.zenghi.com/qccom-guides/lab/en/circuit/).
