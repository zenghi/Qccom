# QCCOM 示波器两端都显示 1.5 V，还有纹波吗？

简体中文 · [English](embedded-debugging-en/27-pwm-ripple.md) · [求解器结果](embedded-debugging-en/samples/pwm-ripple/ripple.csv) · [示波器读数](embedded-debugging-en/samples/pwm-ripple/scope.csv)

**有可能。** 在 10 kHz 的一组稳态回放中，CH2 的范围显示为 `1.5 V–1.5 V`，也没有频率标签。查看格式化之前的轨迹，最高和最低电压仍相差 8.01 mV。先用 CH1 核对方波频率，再看 CH2 的滤波效果。

把频率从 100 Hz 提到 10 kHz，保持 0–5 V 和 30% 占空比。三个周期的平均电压都接近 1.5 V，峰峰纹波却相差约 98 倍。

![每条线横跨自己的一个周期，前 30% 为高电平。100 Hz 有明显的充放电过程，10 kHz 输出在 1.5 V 附近轻微变化。](embedded-debugging-en/samples/pwm-ripple/ripple.svg)

## 在 C5 里找到两个读数

1. 打开「工具箱 → 电路和接线」中的 [C5「PWM 加 RC 滤波变模拟电压」](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/assets/circuit/examples.txt#L487-L495)。核对 G1 频率为 1 kHz、占空比为 30%，R1 为 10 kΩ、C1 为 1 µF。示例默认通电。CH1 接 G1.OUT，CH2 接 R1.2。本版还有 CH3，接在电容回路的地端。
2. 在下方示波器选择电压，关闭「触发」，解除「停住」。先在 1 kHz 时选 500 µs/div。等输出稳定，再按「停住」。十格覆盖五个周期。[通道标题](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuitview/scope.rs#L144-L192)先显示当前值，再显示范围，最后可能还有频率。用 CH2 范围上限减下限，得到近似峰峰值。
3. 每次先解除「停住」，再只改 G1 频率。100 Hz 选 5 ms/div，10 kHz 选 50 µs/div。每次都等新波形铺满窗口。电压通道共用纵轴，几毫伏的变化放在 5 V 方波旁很难看清。两个极值的中点也不一定等于时间平均值。

## 对照计算

下表来自 QCCOM 求解器的独立定步长实验，每周期 4,000 步。图中横轴把各自一个周期归一化为 100%，三个周期实际时长不同。平均值由一整周期等间隔采样求得。

| 频率 | 周期 | 高电平持续 | CH2 最低至最高 | CH2 平均 | 峰峰纹波 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 100 Hz | 10 ms | 3 ms | 1.0202–2.0472 V | 1.5000 V | 1026.97 mV |
| 1 kHz | 1 ms | 0.3 ms | 1.4481–1.5525 V | 1.5000 V | 104.46 mV |
| 10 kHz | 0.1 ms | 0.03 ms | 1.4947–1.5052 V | 1.5000 V | 10.45 mV |

稳态下，理想电容一周期内的净电荷变化为零，串联电阻上的平均压降也为零，理想输出平均值为 5 × 30% = 1.5 V。频率升高后，每次充电和放电的时间都变短，摆幅随之减小。上表第一行与最后一行的峰峰值相差约 98 倍。

## 为什么同一组数据会有三个答案？

以 10 kΩ、10 kHz 为例。将同一个稳态周期重复 12 次，回放从周期的 10% 处开始，在最后五个周期核对读数。

| 在哪里看 | 读数 | 发生了什么 |
| --- | --- | --- |
| [求解器](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuit/solver.rs#L383-L397)全部步进值 | 10.452684 mV | 每个周期 4,000 步，直接取峰峰值 |
| [保存的 CH2 轨迹](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuit/sim.rs#L174-L193) | 8.005738 mV | 变化小于 2 mV 且间隔小于 2 ms 时，程序会暂存采样点，可能略去局部极值 |
| [格式化的电压范围](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuitview/scope.rs#L35-L44) | 1.5 V–1.5 V | 两端显示成相同的数字，不能据此断定纹波为零 |

在[示波器对照表](embedded-debugging-en/samples/pwm-ripple/scope.csv)中筛选 `R1_ohm=10000`、`Hz=10000`。只把回放起点 `offset_pct` 从 10 改为 0，轨迹的峰峰值就变为 10.026693 mV，标题显示 1.49 V–1.5 V。这里改变的是开始保存轨迹的相位，电路没有变化。

**频率栏为什么空白？** [估频函数](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/src/circuitview/scope.rs#L51-L78)检查最近一秒的轨迹。电压摆幅小于 50 mV 时跳过估频，还要求至少三次向上穿过中间电平。表中 `CH2_Hz` 留空表示没有估计值。刚启动时的瞬态也可能影响这一秒的判断。

**为什么和官网手算例不同？** [官网的核对项](https://www.zenghi.com/qccom-guides/lab/circuit/#example)选用 1 kΩ × 1 µF，得到 1 ms。程序 C5 的 R1 为 10 kΩ，外部 RC 为 10 ms。若在 1 kHz 下把 R1 改成 1 kΩ，本实验得到 984.38 mV，平均电压仍近似 1.5 V。改变频率前先检查阻容参数。

[完整表](embedded-debugging-en/samples/pwm-ripple/ripple.csv)同时保留两种电阻及两种步长的计算结果。模型包含信号源内阻和电容等效串联电阻。在 Linux 下单独编译了求解器、轨迹存储、读数与估频函数，未运行完整桌面界面或实测电路。桌面采用自适应步长，采样范围及瞬态阶段也会影响示波器读数。

[独立站 PWM 光标练习](https://qccom-lab.violetgoldfinch1.chatgpt.site/#pwm) · [QCCOM 示波器说明](https://github.com/zenghi/Qccom/blob/76089cc73a0c2bc5ca4d51c21b0dc5565c3bf46a/docs/USER_GUIDE.zh-CN.md#L746)

在上面的光标练习中，选 `pwm_a`，A 保持在 10 µs，B 选 110 µs，两次上升沿相差 100 µs，频率为 10 kHz。这个 VCD 样本的占空比是 25%，C5 练习用的是 30%。
