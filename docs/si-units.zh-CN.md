# PWM 的三个寄存器值相同，周期为什么能差十亿倍？

[English](embedded-debugging-en/47-si-units.md) · [在网页切换时钟与目标](https://qccom-lab.violetgoldfinch1.chatgpt.site/si#base) · [下载 48 条单位样例、18 组定时器对照与 Python 脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/si.zip)

看到 `PSC / ARR / CCR = 0 / 3599 / 1800` 时，先核对**定时器时钟**。同样数 3600 个输入时钟，时钟为 `72 MHz` 时需要 50 微秒，换成 `72 mHz` 就需要 50,000 秒。

下面用刻意放慢的时钟做数值练习。无需连接设备。实际配置请先查芯片的时钟树、可用频率和计数器位宽。

## 先改一个字母，再改两个输入

按 `Ctrl+Shift+B`，选择「计算 → 定时器 / PWM」。保持「占空比」为 50%，关闭「32 位计数器」。两个输入框都按 Hz 读数。输完后等界面更新，核对顶部推荐的一组。

| 定时器时钟 | 目标频率 | QCCOM 更新后 | 一个周期 |
| --- | --- | --- | --- |
| [72 MHz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si#base) | 20 kHz | 0 / 3599 / 1800 | 50 µs |
| [72 mHz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si#milli) | 20 kHz | 这个频率做不到 | — |
| [72mhz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si#case) | 20 kHz | 时钟文字显示错误色，结果区消失 | — |
| [72 mHz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si#both) | 20 µHz | 0 / 3599 / 1800 | 50,000 s |

第二行能读出 `0.072 Hz`，只是时钟低于目标。第三行的 `h` 是小写，解析失败。若要恢复原来的 72 兆赫，要同时检查 `M` 和 `H`，也可以输入 `72M`。第四行目标可直接输入 `20u`，避免查找微符号。

第一行的时钟和目标相除是 `72,000,000 / 20,000 = 3600`。第四行换成 `0.072 / 0.000020 = 3600`。两行的 `(PSC + 1) × (ARR + 1)` 都是 3600，50% 占空比对应一半的计数步。计算周期时要再除以各自的时钟频率。

## 把显示值填回去，为什么误差会变？

把时钟调回 `72 MHz`。先输入下表第一行的目标，再把「实际频率」栏显示的文字填入「目标频率」。

| 目标频率 | PSC / ARR / CCR | 实际频率显示 | 频率误差 |
| --- | --- | --- | --- |
| [1234567 Hz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si#exact) | 0 / 57 / 29 | 1.241 MHz | +0.5518% |
| [1.241 MHz](https://qccom-lab.violetgoldfinch1.chatgpt.site/si#back) | 0 / 57 / 29 | 1.241 MHz | +0.0306% |

两个结果都取 `72,000,000 / 58 ≈ 1,241,379.31 Hz`。重新输入的目标却从 1,234,567 变成了 1,241,000 Hz。误差按 `(实际值 − 目标值) / 目标值 × 100%` 计算。保留原始目标，才能复现第一行。

对照网页下方的单独格式化练习。直接格式化 **1,234,567 Hz** 得到 **1.235 MHz**，再读回时多了 433 Hz。定时器面板会先选出能实现的频率，再格式化那个结果。

## 离线复算

把 [check_si.py](embedded-debugging-en/samples/si-units/check_si.py)、[units.tsv](embedded-debugging-en/samples/si-units/units.tsv) 和 [timer.tsv](embedded-debugging-en/samples/si-units/timer.tsv) 放在同一目录。用 Python 3.8 以上版本在该目录运行，Windows 可把 `python3` 换成 `py -3`。只用标准库。

```sh
python3 check_si.py --check
python3 check_si.py --clock "72 mHz" --target 20u
python3 check_si.py --clock 72mhz
python3 check_si.py --target "1234567 Hz"
```

`invalid` 表示无法解析，`unreachable` 表示已解析但没有候选组合。脚本针对有限十进制样例，按 16 位、50% 占空比计算第一组，不校验物理单位。样例已和 Rust 函数对照，主要输入还在中英文面板摘录上做过无窗口验证。未运行 Windows 或 Linux 安装包，未实测硬件波形。

[单位解析与显示](../src/toolbox/hwcalc.rs#L66-L124) · [定时器计算](../src/toolbox/hwcalc.rs#L374-L402) · [面板](../src/app/toolbox4.rs#L853-L923) · [六组参数的占空比对照](https://github.com/zenghi/Qccom/blob/master/docs/timer-pwm.zh-CN.md) · [官网的 100 Hz 与 10 kHz 周期练习](https://www.zenghi.com/qccom-guides/lab/circuit/#example)
