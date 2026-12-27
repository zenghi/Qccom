# Why does the QCCOM VCD cursor skip 20 ns?

[简体中文](../vcd-xz.zh-CN.md) · English

The bus reads `X` at two consecutive cursor stops. Between them, the file contains another write. To tell which bit went high impedance, inspect the VCD text. A lowercase `x` means unknown and `z` means high impedance. Either can produce the bus label `X` in QCCOM.

[Start at 10 ns](https://qccom-lab.violetgoldfinch1.chatgpt.site/xz-en#data-10) · [Inspect 20 ns](https://qccom-lab.violetgoldfinch1.chatgpt.site/xz-en#data-20) · [Download the offline kit](https://qccom-lab.violetgoldfinch1.chatgpt.site/xz.zip)

## Reproduce it with two keystrokes

1. Download the raw [bus.vcd](samples/xz/bus.vcd). It contains a single line and a four-bit bus with a 1 ns tick. No board is needed.
2. Press `Ctrl+Shift+B` and choose **Data & protocols** and **VCD waveforms**. Open the file with an empty filter and the full time span in view. Before you place A, the left column reads the values at the right edge of the view.
3. Click `data[3:0]` on the left. Press Right twice. A stops at 10 and 30 ns. Press Left once to return to 10 ns. To check 20 ns directly, left-click the waveform to place A. A right-click places B.

| Time | Line input / label | Bus input | Bus label | Last stored bus event |
| ---: | --- | --- | --- | ---: |
| 0 ns | `0` / `0` | `0000` | `0` | 0 ns |
| 10 ns | `x` / `x` | `10x0` | `X` | 10 ns |
| 20 ns | `z` / `x` | `10z0` | `X` | 10 ns |
| 30 ns | `1` / `1` | `11z0` | `X` | 30 ns |
| 40 ns | `0` / `0` | `1100` | `C` | 40 ns |

## Find the missing change

Look for `b10z0 "` under `#20`. Bit `data[1]` is `z`. The parser keeps a mask of known ones and a flag for any x or z. Both `10x0` and `10z0` give `1000` with the flag set, so the parser skips the second record. A zero in that mask alone cannot establish that a pin is low.

At 30 ns, `data[2]` goes from 0 to 1 and the mask becomes `1100`. The flag remains set, so the label stays `X`. The two spans have the same shading. Use the arrow keys to find the boundary. At 40 ns the flag clears, and the label becomes hexadecimal `C`. The final `#50` carries no new value.

**Change just one bit.** In a copy, replace `10z0` at 20 ns with `11z0`. Leave the 30 ns write alone. Save under a new name, open it, select the bus and step forward from the start. The stops move to 10, 20 and 40 ns. The 20 ns write now changes the mask and 30 ns repeats it. The single line keeps its original stops.

## Verify offline

Keep the original `bus.vcd` beside [check_xz.py](samples/xz/check_xz.py) and [values.tsv](samples/xz/values.tsv). Use Python 3.9 or later. On Windows, `py -3` can replace `python3`.

```sh
python3 check_xz.py --check --ns 20
python3 check_xz.py --signal line --ns 20
python3 check_xz.py --pairs
```

The first command checks both signals at every whole nanosecond from 0 through 50. Its last line should read `data t=20ns raw=10z0 label=X last=10 prev=10 next=30`. The `last` lookup includes the cursor time. The `prev` and `next` lookups exclude it. A dash means there is no event in that direction.

`--pairs` tries two four-bit writes at distinct times using `0 1 x z` for each bit. Of 65,536 ordered pairs, 256 repeat the input, 9,264 merge despite different inputs, 48,096 keep a second event with both labels reading `X`, and 7,920 change the label. This checker models the sample and these separate writes only.

The original Rust parser produced the reference results. Headless egui tests covered the panel’s key handling and drawing commands. The Windows and Linux desktop packages were not run.

[Bit parsing](../../src/toolbox/vcd.rs#L82-L90) · [Merging](../../src/toolbox/vcd.rs#L233-L253) · [Labels and navigation](../../src/toolbox/vcd.rs#L23-L53) · [Selection](../../src/app/toolbox5.rs#L495-L524) · [Shading](../../src/app/toolbox5.rs#L755-L772) · [Measure PWM](07-vcd-pwm.md) · [Official guides](https://www.zenghi.com/qccom-guides/en/)
