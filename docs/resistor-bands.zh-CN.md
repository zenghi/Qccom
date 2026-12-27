# 输入 4K75，为什么四环读出 4.8 kΩ？

[English](embedded-debugging-en/42-resistor-bands.md) · [并排看两种色环](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands#4K75) · [下载 34 组示例和离线脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands.zip)

`4K75` 表示 4750 Ω。四环只能写下两位有效数字，47.5 取整到 48，再乘 100 Ω，结果是 **4800 Ω**。五环多留一位，可以写出 **4750 Ω**。

## 只切换「五环」

按默认快捷键 `Ctrl+Shift+B` 打开 QCCOM 工具箱，在「计算」中打开「电阻计算」，选「色环」。将「阻值」替换为 `4K75`，先关闭「五环」，然后打开。两次都从左边开始读，倒数第二道是倍率，最后一道是公差。

| 模式 | 从左到右 | 有效数字 × 倍率 | 按示例公差计算的区间 |
| --- | --- | --- | --- |
| 四环 | 黄 · 灰 · 红 · 金 | 48 × 100 Ω | 4800 Ω ±5%，即 4560 至 5040 Ω |
| 五环 | 黄 · 紫 · 绿 · 棕 · 棕 | 475 × 10 Ω | 4750 Ω ±1%，即 4702.5 至 4797.5 Ω |

**为什么五环有两道棕色？** 第一棕把 475 乘以 10，第二棕给出 ±1%。换成 [4R7](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands#4R7) 看四环，末尾两道金色依次表示 ×0.1 和 ±5%。

## 先看取整，再看公差

- **取整偏差**相对输入算。四环比输入大 50 Ω，约 1.053%。[4k704](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands#4k704) 和 [4k705](https://qccom-lab.violetgoldfinch1.chatgpt.site/bands#4k705) 都被四环写作 4700 Ω，只有后者出现提示。[界面](https://github.com/zenghi/Qccom/blob/e511183dc5b794853de41e00eca0267748e4d805/src/app/toolbox4.rs#L691-L737)在相对偏差大于 0.1% 时才提示。
- **公差范围**以色环写出的标称值为中心。假设读数是 4700 Ω，它在四环区间内，比五环下限低 2.5 Ω。换成 4790 Ω 就同时落在两者之内。仅凭读数无法反推末环。实际选料需核对实物标记和规格书，测量时还要考虑仪表误差、温度和并联支路。
- **标准系列**另查表。QCCOM [内置 E96](https://github.com/zenghi/Qccom/blob/e511183dc5b794853de41e00eca0267748e4d805/src/toolbox/hwcalc.rs#L14-L19) 有 4750 Ω。四环取整出的 4800 Ω 在内置 E24、E96 两表里都找不到。

## 用色名复算

把 [bands.tsv](embedded-debugging-en/samples/resistor-bands/bands.tsv) 和 [read_bands.py](embedded-debugging-en/samples/resistor-bands/read_bands.py) 放在同一目录，用 Python 3.8 以上版本运行。脚本从色名反算阻值，按含端点的区间判断。命令中的读数单位为 Ω。去掉参数可查看全部 34 组。

```sh
python3 read_bands.py 4K75 --reading 4700
python3 read_bands.py 4K75 --reading 4790
```

区间判断是配套练习。QCCOM 的[色环函数](https://github.com/zenghi/Qccom/blob/e511183dc5b794853de41e00eca0267748e4d805/src/toolbox/hwcalc.rs#L208-L225)在 [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) 和 [v3.6.0 预发布版](https://github.com/zenghi/Qccom/releases/tag/v3.6.0) 的源码中一致。界面核对使用无窗口 egui，未测试桌面安装包或实际元件。

接着试试[按公差上下限算 LED 电流](led-current.zh-CN.md)，或在[官网电路实验](https://www.zenghi.com/qccom-guides/lab/circuit/)中改变电阻值。
