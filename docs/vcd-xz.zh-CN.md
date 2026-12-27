# VCD 文件里有 20 ns，为什么 QCCOM 从 10 ns 跳到了 30 ns？

简体中文 · [English](embedded-debugging-en/53-vcd-xz.md)

用方向键检查一条四位总线时，游标 A 连续两次停在 `X` 上，中间还跳过了一行。要判断哪一位进入高阻态，先看原始 VCD 文件。`x` 表示未知，`z` 表示高阻。QCCOM 的总线读数 `X` 可以对应这两种情况。

[在 10 ns 开始实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/xz#data-10) · [查看 20 ns 原值](https://qccom-lab.violetgoldfinch1.chatgpt.site/xz#data-20) · [下载离线包](https://qccom-lab.violetgoldfinch1.chatgpt.site/xz.zip)

## 用两次按键复现

1. 保存 [bus.vcd](embedded-debugging-en/samples/xz/bus.vcd) 的原始文件。它包含一条单线和一条四位总线，每个时间刻度为 1 ns，无需接板。
2. 按 `Ctrl+Shift+B` 打开工具箱，在「数据和协议」中选择「VCD 波形」。打开文件，清空筛选，保持全幅。还没放置 A 时，左栏显示视图右端的值。
3. 点左栏信号名 `data[3:0]`，按两次右方向键。A 先到 10 ns，再到 30 ns。按一次左方向键会回到 10 ns。若要直接看 20 ns，可在波形区左击放置 A。右击放置的是 B。

| 时间 | 单线原值 / 左栏 | 总线原值 | 总线左栏 | 最近的总线记录 |
| ---: | --- | --- | --- | ---: |
| 0 ns | `0` / `0` | `0000` | `0` | 0 ns |
| 10 ns | `x` / `x` | `10x0` | `X` | 10 ns |
| 20 ns | `z` / `x` | `10z0` | `X` | 10 ns |
| 30 ns | `1` / `1` | `11z0` | `X` | 30 ns |
| 40 ns | `0` / `0` | `1100` | `C` | 40 ns |

## 怎么找回消失的变化？

在文件中找到 `#20` 下的 `b10z0 "`，其中 `data[1]` 是 `z`。解析器记录明确为 1 的位置和一个「含 x 或 z」标记。`10x0` 与 `10z0` 都得到 `1000` 和已置位的标记，因此 20 ns 没有另存记录。这个位图只用于比较，不能据此断言引脚为低电平。

到 30 ns，`data[2]` 从 0 变成 1，位图变为 `1100`。标记仍然存在，所以左栏仍显示 `X`。波形上的两段填色相同，按方向键可以定位分界。40 ns 标记清除，左栏用十六进制显示 `C`。`#50` 只有时间戳，没有下一条记录。

**试着只改一位。** 在副本中将 20 ns 的 `10z0` 改为 `11z0`，保留 30 ns 的原值，另存为新文件并打开。再次选中总线，从头按右方向键，停点会变成 10、20、40 ns。此时 20 ns 产生变化，30 ns 重复了上一条。单线的停点没有改变。

## 离线核对

把 [check_xz.py](embedded-debugging-en/samples/xz/check_xz.py)、[values.tsv](embedded-debugging-en/samples/xz/values.tsv) 和原始 `bus.vcd` 放在同一目录。使用 Python 3.9 或更新版本，Windows 可将 `python3` 换成 `py -3`。

```sh
python3 check_xz.py --check --ns 20
python3 check_xz.py --signal line --ns 20
python3 check_xz.py --pairs
```

第一条命令核对两个信号在 0 至 50 ns 每个整数时刻的值，最后一行应为 `data t=20ns raw=10z0 label=X last=10 prev=10 next=30`。`last` 包含当前时刻，`prev` 和 `next` 分别严格向前、向后查找。`-` 表示该方向没有记录。

`--pairs` 枚举两次不同时刻写入的所有四位组合，每位可选 `0 1 x z`。65,536 对中，256 对原文相同，9,264 对原文不同但合并，48,096 对都显示 `X` 仍保留第二条，7,920 对读数不同。脚本只演示这组信号和分时写入规则。

用原始 Rust 解析器复算了上述结果，并在无窗口 egui 测试中检查了面板的按键和绘图。未运行 Windows 或 Linux 桌面安装包。

[位解析](../src/toolbox/vcd.rs#L82-L90) · [记录合并](../src/toolbox/vcd.rs#L233-L253) · [数值与跳转](../src/toolbox/vcd.rs#L23-L53) · [信号选择](../src/app/toolbox5.rs#L495-L524) · [区间填色](../src/app/toolbox5.rs#L755-L772) · [双游标测 PWM](vcd-pwm.zh-CN.md) · [官网教程](https://www.zenghi.com/qccom-guides/)
