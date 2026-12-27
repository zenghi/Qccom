# Same PWM registers, a billion times the period

[简体中文](../si-units.zh-CN.md) · [Try the clock and target pairs](https://qccom-lab.violetgoldfinch1.chatgpt.site/si-en#base) · [Download 48 unit examples, 18 timer cases and a Python checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/si.zip)

When you see `PSC / ARR / CCR = 0 / 3599 / 1800`, check the **timer clock**. Counting 3,600 ticks takes 50 microseconds at `72 MHz` and 50,000 seconds at `72 mHz`.

The very slow clock is a numerical exercise. No board is required. For a real device, check its clock tree, supported frequencies and counter width.

## Change one letter, then scale both inputs

Press `Ctrl+Shift+B` and open **Calculators → Timer / PWM**. Set **Duty** to 50% and turn off **32-bit counter**. Both fields use Hz. Read the first recommended combination after the panel refreshes.

| Timer clock | Target frequency | Updated QCCOM result | Period |
| --- | --- | --- | --- |
| [72 MHz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si-en#base) | 20 kHz | 0 / 3599 / 1800 | 50 µs |
| [72 mHz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si-en#milli) | 20 kHz | This frequency can't be reached | — |
| [72mhz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si-en#case) | 20 kHz | Clock text changes to the error color and results disappear | — |
| [72 mHz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si-en#both) | 20 µHz | 0 / 3599 / 1800 | 50,000 s |

Row two parses as `0.072 Hz`, below the target. Row three fails to parse because the `h` is lowercase. To restore 72 megahertz, check both `M` and `H`, or type `72M`. In row four you can type `20u` instead of hunting for the micro sign.

The clock-to-target ratio is `72,000,000 / 20,000 = 3600` in the first row and `0.072 / 0.000020 = 3600` in the last. Both give `(PSC + 1) × (ARR + 1) = 3600`. Half the count steps give 50% duty. To get the period in seconds, divide 3,600 by the clock frequency in each row.

## Why does entering the displayed frequency change the error?

Restore the clock to `72 MHz`. Enter the first target below, then copy the text shown under **Actual frequency** into **Target frequency**.

| Target frequency | PSC / ARR / CCR | Actual frequency shown | Frequency error |
| --- | --- | --- | --- |
| [1234567 Hz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si-en#exact) | 0 / 57 / 29 | 1.241 MHz | +0.5518% |
| [1.241 MHz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si-en#back) | 0 / 57 / 29 | 1.241 MHz | +0.0306% |

Both produce `72,000,000 / 58 ≈ 1,241,379.31 Hz`. The target changed from 1,234,567 to 1,241,000 Hz. Error is `(actual − target) / target × 100%`. Keep the original target to reproduce the first row.

Compare the separate formatting exercise at the bottom of the lab. Formatting **1,234,567 Hz** directly gives **1.235 MHz**. Reading that label back adds 433 Hz. The timer panel finds an achievable frequency first and formats that result.

## Reproduce offline

Save [check_si.py](samples/si-units/check_si.py), [units.tsv](samples/si-units/units.tsv) and [timer.tsv](samples/si-units/timer.tsv) in one folder. Run the following there with Python 3.8 or newer. On Windows, substitute `py -3` for `python3` if needed. Only the standard library is required.

```sh
python3 check_si.py --check
python3 check_si.py --clock "72 mHz" --target 20u
python3 check_si.py --clock 72mhz
python3 check_si.py --target "1234567 Hz"
```

`invalid` means parsing failed. `unreachable` means the numbers parsed but yielded no candidate. The script covers finite decimal examples and the first 16-bit result at 50% duty. It does not validate physical dimensions. Checks used the Rust functions and headless runs of the Chinese and English panel excerpts for the main cases. Windows and Linux release binaries and hardware waveforms were outside the test.

[Parsing and formatting](../../src/toolbox/hwcalc.rs#L66-L124) · [Timer calculation](../../src/toolbox/hwcalc.rs#L374-L402) · [Panel](../../src/app/toolbox4.rs#L853-L923) · [Compare six duty cycles](https://github.com/zenghi/Qccom/blob/master/docs/embedded-debugging-en/15-timer-pwm.md) · [100 Hz and 10 kHz periods on zenghi.com](https://www.zenghi.com/qccom-guides/lab/en/circuit/#example)
