# 六组定时器参数都是 20 kHz，为什么 PWM 占空比不同？

[English](embedded-debugging-en/15-timer-pwm.md) · [切换六组参数](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer#20000-16-33.3-1) · [下载离线示例](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer-pwm.zip)

定时器时钟为 72 MHz，目标频率为 20 kHz，目标占空比为 33.3%。QCCOM 列出的六组参数都能给出 50 µs 的周期。第一组的占空比却是 **33.305556%**，第二组为 **33.277778%**。原因在于高电平必须占用整数个计数步。

![前三组 PWM 下降沿的局部放大图，虚线为目标，横轴为输入时钟周期数](embedded-debugging-en/samples/timer/pwm-steps.svg)

## 在 QCCOM 里找到这六行

1. 打开 **工具箱**，在 **计算** 分组中选择 **定时器 / PWM**。先关闭 **32 位计数器**，按 16 位计算。
2. **定时器时钟**填 `72M`，**目标频率**填 `20k`，两个输入框都使用 Hz。这里需要的是送入定时器预分频器的时钟，可能与 CPU 时钟不同。
3. 点击**占空比**的数值，直接输入 `33.3`，百分号由界面提供。读取首选结果的 PSC、ARR 和 CCR。CCR 下方的 **33.31%** 是保留两位小数的计算占空比。
4. 在**其他组合**里查看各行。第一行就是上方的首选组合。“误差”列给出频率误差。要比较占空比，逐行用 CCR 除以 ARR + 1，再乘 100%。

| 组合 | PSC | ARR | 每周期步数 | CCR | 计算占空比 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 0 | 3599 | 3600 | 1199 | 33.305556% |
| 2 | 1 | 1799 | 1800 | 599 | 33.277778% |
| 3 | 2 | 1199 | 1200 | 400 | 33.333333% |

本例假设边沿对齐、向上计数，计数器小于 CCR 时输出高电平。每周期消耗的输入时钟数为 `(PSC + 1) × (ARR + 1)`。表中三行都是 3600，所得频率均为 72,000,000 / 3600 = 20,000 Hz。

第一组每周期有 3600 步，目标高电平占 1198.8 步，取整得到 1199 步。第二组只有 1800 步，每步是两个输入时钟周期，目标高电平占 599.4 步，取整得到 599 步。上图横轴按**输入时钟周期**标注，因此两组的下降沿分别落在 1199 和 1198。把目标改成 **50%**，六组都能用偶数步平分周期。

## 44.1 kHz 下选第一组还是第四组？

把目标频率改为 `44100`，占空比改为 `50`，其余条件不变。首选项显示 **44.091 kHz**、**−0.0212%** 和 **50.03%**。下表从示例 CSV 取数，保留更多小数位。

| 组合 | PSC / ARR / CCR | 频率 | 频率误差 | 计算占空比 |
| --- | --- | ---: | ---: | ---: |
| [第一组](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer#44100-16-50-1) | 0 / 1632 / 817 | 44,090.631 Hz | −0.021245% | 50.030618% |
| [第四组](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer#44100-16-50-4) | 1 / 815 / 408 | 44,117.647 Hz | +0.040016% | 50.000000% |

**第一组的频率更接近目标**，每周期 1633 步，高电平占 817 步，低电平占 816 步。**第四组的高低电平各占 408 步**。如果需要严格对半，先确认应用能否接受第四组的频率偏差。QCCOM 优先按频率误差绝对值排序，排序精度内并列时优先选择步数较多的组合。占空比误差不参与排序。

## 极窄的脉冲去哪了？

试试 [20 kHz、0.01%](https://qccom-lab.violetgoldfinch1.chatgpt.site/timer#20000-16-0.01-1)。在占空比栏点击后键入 `0.01`。第一组有 3600 步，目标高电平只占 0.36 步，CCR 舍入到 0。此时模型中没有高电平脉冲。表中的 20 kHz 表示计数周期的重复率。

再把频率改成 `1k`。16 位首选组合有 36000 步，CCR 为 4，占空比约 0.011111%。32 位首选组合有 72000 步，CCR 为 7，占空比约 0.009722%。两者在首选结果里都显示 **0.01%**。遇到这样的舍入，直接比较计数值会更清楚。

## 离线复算

保存 [timer_pwm.py](embedded-debugging-en/samples/timer/timer_pwm.py) 和 [timer.csv](embedded-debugging-en/samples/timer/timer.csv)。在同一目录使用 Python 3.9 或更高版本运行，只需标准库。

```sh
python3 timer_pwm.py 20000 16 33.3
python3 timer_pwm.py 44100 16 50
python3 timer_pwm.py > reproduced.csv
```

前两条命令各输出六行候选。第三条输出三种频率、两种位宽和四种目标占空比下的 144 行结果。比较 `err_pct` 时看频率误差，比较 `actual_pct` 时看计算占空比。

示例核对了 [v1.9.7 算法](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/hwcalc.rs#L363-L402)、[3.3.0 源码](https://github.com/zenghi/Qccom/blob/790cdd8fcf81507dcb8596aa6021bebdf6511e37/src/toolbox/hwcalc.rs#L363-L402)与[界面显示逻辑](https://github.com/zenghi/Qccom/blob/790cdd8fcf81507dcb8596aa6021bebdf6511e37/src/app/toolbox4.rs#L853-L925)。数据来自源码和模拟。未配置定时器或测量实物。实际使用前请核对时钟树、计数模式和输出极性。

[用 VCD 游标测量周期和脉宽](https://github.com/zenghi/Qccom/blob/master/docs/vcd-pwm.zh-CN.md) · [官网 PWM 与 RC 滤波仿真](https://www.zenghi.com/qccom-guides/lab/circuit/)
