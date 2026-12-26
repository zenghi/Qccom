# I²C 上拉电阻并联，为什么第三只会让总线更难拉低？

简体中文 · [English](embedded-debugging-en/09-i2c-pullups.md) · [在线切换上拉](https://qccom-lab.violetgoldfinch1.chatgpt.site/i2c) · [下载 216 组计算数据](embedded-debugging-en/samples/i2c/pullups.csv)

假设三块板已经共用一条 SDA，每块板都有一只可选的 2.2 kΩ 上拉，全部接到同一 3.3 V 电源。总电容固定为 200 pF，速率为 400 kHz。**启用两只时，两项指标都在范围内。** 第三只让上升沿更快，却把维持 0.4 V 低电平所需的灌电流从 2.64 mA 提高到 3.95 mA，超过本例采用的 3 mA。

![单只上拉的上升时间超过 300 ns，三只并联所需灌电流超过 3 mA，两只并联均在范围内。白色刻线标出各项上限。](embedded-debugging-en/samples/i2c/pullups.svg)

| 启用数量 | 等效电阻 | 30% 至 70% 上升时间 | 低电平所需灌电流 | 400 kHz 下的判断 |
| ---: | ---: | ---: | ---: | --- |
| 1 | 2200 Ω | 372.8 ns | 1.32 mA | 上升时间超过 300 ns |
| 2 | 1100 Ω | 186.4 ns | 2.64 mA | 两项都在范围内 |
| 3 | 733.3 Ω | 124.3 ns | 3.95 mA | 所需灌电流超过 3 mA |

## 在 QCCOM 中核对范围

1. 按 `Ctrl+Shift+B` 打开[工具箱](USER_GUIDE.zh-CN.md#工具箱)，在「计算」中选择「I2C 上拉电阻」。电源填 `3.3`，总线电容填 **`200p`**，选 **400 kHz**。电容框以 F 为单位，漏掉 `p` 会把 `200` 当成 200 F。
2. 查看最小值 **966.667 Ω**、最大值 **1.77 kΩ**、建议值 **1.5 kΩ**。建议值是一只 E24 系列电阻的候选值。若已装多只，要把它们的等效电阻与上下限比较。两只相同电阻并联时阻值减半，得 1.1 kΩ。此时无需再并接一只 1.5 kΩ。
3. 只把速率改成 **100 kHz**。允许的上升时间放宽到 1000 ns，电阻上限变成 **5.901 kΩ**。此时单只 2.2 kΩ 也符合模型。三只并联仍需 3.95 mA，因为降速没有改变电源和电阻。

QCCOM 给出单条线的阻值范围。[在线实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/i2c)另算并联后的阻值、电流和理想上升沿。固定电容和电阻时，切换速率改变的是判断限值，曲线本身不会改变。

## 没有建议值时，看上下限

回到 400 kHz，依次输入下面两个电容值。

- **`360p`** 时，区间约为 966.7 至 983.5 Ω。区间仍存在，但 910 Ω 偏低，1 kΩ 偏高，中间没有单颗 E24 标称值。
- **`400p`** 时，上升时间要求电阻不超过 885.2 Ω，灌电流要求至少 966.7 Ω。此时没有电阻能兼顾两项，工具会提示降低速率或减少负载。

接近边界时请对照未舍入的上下限。所查版本的 [E24 枚举](https://github.com/zenghi/Qccom/blob/6f5444bdfcbee8bfb3db2e705c2c229cb6efd284/src/toolbox/hwcalc.rs#L36-L47)在两端各放宽 0.1%。例如输入 `354.2p`，计算上限约为 999.621 Ω，[选值逻辑](https://github.com/zenghi/Qccom/blob/6f5444bdfcbee8bfb3db2e705c2c229cb6efd284/src/app/toolbox4.rs#L943-L958)仍会列出 1 kΩ。这个候选略高于理论上限。网页和 CSV 使用 10 pF 步长，按严格区间选值。

## 复算与实板检查

对同一条线，若电阻相等，`R = 2200 Ω / 启用数量`。阻值不同时用 `1/R = 1/R1 + 1/R2 + …`。把 R 换算为 Ω、C 换算为 F，则上升时间 `tr = 0.8473 × R × C`，单位为秒。低电平时所需灌电流 `I = (3.3 V − 0.4 V) / R`，单位为安培。白色刻线表示各自的上限。CSV 中 `rise_ok`、`sink_ok` 和 `range_exists` 分别表示上升时间合格、灌电流合格和可用区间存在，1 表示是，0 表示否。

本例只切换上拉。增减实际开发板会改变电容。SDA 和 SCL 需要分别核算，也要计入主板已有的上拉。实板请查器件的低电平驱动能力、电阻容差和漏电，实测波形后再选值。数值来自计算及 QCCOM v1.9.7 和 6f5444b 的源码函数测试，未实测板卡。

[TI 计算依据](https://www.ti.com/document-viewer/lit/html/SLVA689A/GUID-38B23BAF-3DD3-450C-BA84-15AFD996E5A4) · [TI 同参数示例](https://www.ti.com/document-viewer/lit/html/SLVA689A/GUID-0F9C33EB-39A5-49B1-BEE8-D84AF11D4A5D) · [QCCOM 计算函数](https://github.com/zenghi/Qccom/blob/6f5444bdfcbee8bfb3db2e705c2c229cb6efd284/src/toolbox/hwcalc.rs#L404-L444) · [官网 RC 电路练习](https://www.zenghi.com/qccom-guides/lab/circuit/)
