# Why does a change from 0x25 to 0xA5 show no field changes?

[简体中文](../svd-fields.zh-CN.md) · [Compare the bits](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd-en#25-A5) · [Download the sample, 256 reference bytes and checker](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd.zip)

**Check the raw values and the bits covered by the SVD.** Here `0x25` and `0xA5` differ only at bit 7. QCCOM's Dump compare shows the register change. The rows underneath list named fields whose values changed, so there are no field rows for this pair.

## Reproduce it in QCCOM

[lab.svd](samples/svd-fields/lab.svd) describes a fictional 8-bit register called `LAB->CTRL` at `0x00001004`. No board is needed. Note your previous SVD path. A manual path [takes priority over automatic selection](https://github.com/zenghi/Qccom/blob/642c8fdebe47e1627888b0eff4fd5c1e147d0323/src/app/toolbox4.rs#L202-L222). Restore it after the exercise, clearing the box if it was empty.

1. Press the default shortcut `Ctrl+Shift+B`. Under **Firmware & chips**, open **SVD registers**. Load the extracted `lab.svd`, expand LAB, select CTRL and click **Reset value**. Expect `0xA5` with decimal 165 alongside.
2. Click bit 7 in the diagram. The value becomes `0x25`, or 37. GAIN still reads 2, MODE reads 2 (Stream) and EN reads 1.
3. Press `Ctrl+Shift+P`, search for **Register panel (SVD)** and select **Dump compare**. Paste `LAB->CTRL = 0x25` in A and `0x00001004: 0xA5` in B. Use one line per side. Leave A alone and change the value in B as shown below.

| Value in B | XOR with 0x25 | Changed bits | Field changes below the register |
| --- | --- | --- | --- |
| [0xA5](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd-en#25-A5) | 0x80 | 7 | None |
| [0xAD](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd-en#25-AD) | 0x88 | 7, 3 | None |
| [0x23](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd-en#25-23) | 0x06 | 2, 1 | MODE changes from 2 to 1 |
| [0xA3](https://qccom-lab.violetgoldfinch1.chatgpt.site/svd-en#25-A3) | 0x86 | 7, 2, 1 | MODE changes from 2 to 1 |

## Account for the whole byte

Bit 0 is the least significant bit. GAIN uses bits 6 through 4, MODE uses bits 2 and 1, and EN uses bit 0. Together they cover `0x77`. That leaves `0x88`. Two unnamed bits with two possible values each give four bytes with identical fields. Try `0x25`, `0x2D`, `0xA5` and `0xAD` in the lab.

Keep the raw bytes and the SVD revision when saving a log. An unnamed bit means the file leaves it undefined. Check the reference manual for the actual chip before interpreting it.

**Keep the hex prefix.** Enter `25` in the toolbox's **Value** box and move focus away. It becomes `0x19`. Enter `0x25`, select all and paste `A5` in one go. The decimal value stays at 37 and the box reverts to `0x25` on blur. Paste `0xA5` to get 165. Stay within `0x00` to `0xFF` in this exercise.

## Change only MODE

Run [compare_ctrl.py](samples/svd-fields/compare_ctrl.py) with Python 3.8 or later. It uses the standard library and the fixed layout above. The second command sets both MODE fields to Single, yielding `0x23` and `0xA3`. Bit 7 still differs.

```sh
python3 compare_ctrl.py 0x25 0xA5
python3 compare_ctrl.py 0x25 0xA5 --mode 1
```

The [dump comparison](https://github.com/zenghi/Qccom/blob/642c8fdebe47e1627888b0eff4fd5c1e147d0323/src/codeview/regs.rs#L405-L460) and [field operations](https://github.com/zenghi/Qccom/blob/642c8fdebe47e1627888b0eff4fd5c1e147d0323/src/toolbox/svd.rs#L22-L39) were checked against the sources for [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) and the [v3.6.0 prerelease](https://github.com/zenghi/Qccom/releases/tag/v3.6.0). Headless egui tests covered the register detail and comparison views. Desktop packages and hardware were outside the test. Next, [trace a log message to its source](https://www.zenghi.com/qccom-guides/engineering/en/zed/#start).
