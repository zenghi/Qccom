# LED 限流电阻选了 270 Ω，为什么电流还会超过 5 mA？

[English](embedded-debugging-en/14-led-current.md) · [下载脚本、结果表和电流范围图](https://qccom-lab.violetgoldfinch1.chatgpt.site/led-current.zip)

按 3.3 V 供电、LED 正向压降 2.0 V 计算，270 Ω 电阻对应的电流约为 **4.815 mA**。把电源、压降和电阻都换成允许范围内的极端值，电流可能升到 **6.491 mA**。打开 [270 Ω ±5% 实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/led#270-5)，展开八组边界条件，找出电流最大的一行。

## 在 QCCOM 里算标称值

打开 **工具箱**，在 **计算** 分组中选 **电阻计算 → LED 限流**。电源填 `3.3`，LED 压降填 `2.0`。电流栏的单位是 A，输入 `5m` 或 `0.005` 表示 5 mA。单填 `5` 表示 5 A。

计算值为 (3.3 − 2.0) / 0.005 = **260 Ω**。界面显示“选用（E24）”为 **270 Ω**，实际电流约 4.815 mA，电阻功耗约 6.259 mW。“实际”指选用这个标准阻值后，按当前输入算出的电流。

## 把电源和器件公差算进去

下面用自拟条件独立验算。假设一颗 LED 串联一只电阻，电源允许在 3.135–3.465 V 之间变化，LED 正向压降在相关工作条件下为 1.8–2.2 V。忽略驱动和导线压降，要求电流始终在 **2.50–5.00 mA** 内。

![四种组合的电流上下限与目标区间](embedded-debugging-en/samples/led/current-range.svg)

| 标称阻值与公差 | 最小电流 | 最大电流 | 判断 |
| --- | ---: | ---: | --- |
| 270 Ω ±5% | 3.298 mA | 6.491 mA | 超过上限 |
| 330 Ω ±5% | 2.698 mA | 5.311 mA | 超过上限 |
| 360 Ω ±5% | 2.474 mA | 4.868 mA | 低于下限 |
| 360 Ω ±1% | 2.572 mA | 4.672 mA | 两端均达标 |

试试 [360 Ω ±5%](https://qccom-lab.violetgoldfinch1.chatgpt.site/led#360-5)。当电源只有 3.135 V、正向压降达到 2.2 V、电阻达到 378 Ω 时，电阻两端只剩 935 mV。用 935 除以 378，得到约 2.474 mA。把公差[改为 ±1%](https://qccom-lab.violetgoldfinch1.chatgpt.site/led#360-1)，再看最低电流。

以 R 表示标称电阻（Ω），t 表示公差比例（±5% 时取 0.05）。电压用 mV，电流用 mA。最小电流取最低电源、最高压降和最大电阻，最大电流相反。

```text
Imin = (3135 − 2200) / [R × (1 + t)]
Imax = (3465 − 1800) / [R × (1 − t)]

R ≥ (3465 − 1800) / [5.00 × (1 − t)]
R ≤ (3135 − 2200) / [2.50 × (1 + t)]
```

±5% 时允许的标称值约为 350.526–356.190 Ω，落在 E24 相邻两档 330 Ω 和 360 Ω 之间。±1% 时范围扩大到约 336.364–370.297 Ω，其中有 **360 Ω**。阻值系列和电阻公差需要分别核对。

## 离线复算

保存 [led_current.py](embedded-debugging-en/samples/led/led_current.py)，使用 Python 3.9 或更新版本执行。只需标准库。

```sh
python3 led_current.py
python3 led_current.py 360 5
```

第一条命令输出 100–910 Ω 共 24 档 E24 阻值在两种公差下的 48 行结果，可与[汇总表](embedded-debugging-en/samples/led/current.csv)对照。第二条输出 360 Ω ±5% 的八种边界组合。`in_range` 为 0 表示该行超出要求。计算使用未舍入的数值作判断。

标称结果依据 [QCCOM v1.9.7 界面](https://github.com/zenghi/Qccom/blob/v1.9.7/src/app/toolbox4.rs#L645-L688)和 [3.2.0 源码公式](https://github.com/zenghi/Qccom/blob/48971610effadb5e3f996c4fd2f1e16e37e787bb/src/toolbox/hwcalc.rs#L175-L189)。公差计算由本练习独立完成，未测量实板。实际设计请核对器件的电流与温度特性、驱动能力、电阻功耗和降额。

[相关练习 · 官网 PWM 与 RC 滤波仿真](https://www.zenghi.com/qccom-guides/lab/circuit/)
