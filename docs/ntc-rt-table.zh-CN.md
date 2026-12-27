# QCCOM 导出的 NTC 表写着 B=table，为什么改 B 值还会影响读数？

简体中文 · [English](embedded-debugging-en/57-ntc-rt-table.md)

把下例的 `50` 写成 `50°C`，50 °C 对应的 ADC 码就会从 **1365** 变成 **1081**。两份 C 表的注释都写着 `B=table`，25 °C 也都是 2048。**先检查两端的阻值，再核对数组中间的已知点。**

[试试带单位的温度](https://qccom-lab.violetgoldfinch1.chatgpt.site/rt-table#broken-3950-5) · [对照正常输入](https://qccom-lab.violetgoldfinch1.chatgpt.site/rt-table#plain-3950-5) · [试试多一个空格](https://qccom-lab.violetgoldfinch1.chatgpt.site/rt-table#space-3950-5) · [离线核对包](https://qccom-lab.violetgoldfinch1.chatgpt.site/rt-table.zip)

## 用两行合成数据复现

1. 在 **工具箱 → 计算 → ADC / NTC** 选择 12 位、3.3 V、**NTC 接地**。R25 和串联电阻都填 `10k`。先关闭 **用阻值表**，将 **B 值** 设为 `3950`。打开后 B 值会隐藏。
2. 开启 **用阻值表**，用下面两行替换原内容。依次在 **温度** 中填 `0`、`25` 和 `50`。阻值应依次为 20 kΩ、10 kΩ、5 kΩ。

   ```text
   0, 20k
   50, 5k
   ```

3. 将 **查找表** 设为 0 到 50 °C，**步长** 为 5 °C。点击 **C 查找表** 旁的 **复制** 或另存为 `ntc_table.h`。`NTC_N` 应为 11，三个读数在 `ntc_adc[0]`、`[5]` 和 `[10]`。如果步长选 10 °C，数组只有 6 项，`[5]` 是 50 °C，整张表没有 25 °C。
4. 把第二行改成 `50°C, 5k`，再次导出。关掉阻值表把 B 改为 `3435`，再打开，保持两行内容不变。比较两次导出的首项和末项。

| 输入 | B 值 | 0 °C | 25 °C | 50 °C | 表头 |
| --- | --- | ---: | ---: | ---: | --- |
| 原样、交换行序或两个阻值都紧跟 Ω | 两种均可 | 2730 | 2048 | 1365 | `B=table` |
| 第二行写 `50°C, 5k` 或只留第一行 | 3950 | 3156 | 2048 | 1081 | `B=table` |
| 同上 | 3435 | 3037 | 2048 | 1191 | `B=table` |
| `0, 20kΩ` 与 `50, 5 kΩ` | 两种均可 | 2730 | 126 | 2 | `B=table` |
| 关闭阻值表 | 3950 | 3156 | 2048 | 1081 | `B=3950` |
| 关闭阻值表 | 3435 | 3037 | 2048 | 1191 | `B=3435` |

## 读数不对，先查哪一列？

- **改 B 值后两端跟着变。** [解析和计算代码](../src/toolbox/hwcalc.rs#L263-L358)把第一列直接读成数字。`50°C` 会让这一行被跳过。有效行少于两行时，计算回到 B 值模型，导出注释仍取决于[面板开关](../src/app/toolbox4.rs#L786-L847)。正常两行对 ln(R) 做线性插值，中点为两端阻值的几何平均数，恰好也等于 R25。
- **改 B 值没影响，末项却接近零。** 空格也会分列。`50, 5 kΩ` 的第二个字段只有 `5`，即 5 Ω。改成 `50, 5kΩ` 或 `50, 5000`。在本例中输入 **原始值** `1365` 反查，正常表得到 50.00 °C，阻值被拆开的表只有 8.36 °C。
- **两端对上了，中间仍有偏差。** 在正常两行之间插入 `25, 12k`，25 °C 应为 2234。若误写 `25°C, 12k`，两端不变，中间又回到 2048。检查厂家表时也要挑一个实际给出的中间点。

## 在本地核对完整导出

解压离线包，或把 [check_ntc.py](embedded-debugging-en/samples/rt-table/check_ntc.py)、[输入](embedded-debugging-en/samples/rt-table/inputs.tsv)和 [ADC 参考表](embedded-debugging-en/samples/rt-table/cases.tsv)放到同一目录。使用 Python 3.9+。第二条命令对应温度带单位、B 值为 3950、步长为 5 °C 的导出。

```sh
python3 check_ntc.py --check
python3 check_ntc.py --case broken-3950-5 --file ntc_table.h
```

脚本按预期解析结果复算 28 组数据，读取原始 UTF-8 导出的首行参数、三个宏和数组，报告首个不同的索引和温度。多种输入可得到相同的表。请同时保存原始两列数据和 B 值。

本例用[计算源码](../src/toolbox/hwcalc.rs#L263-L358)和中英文无窗口面板验证，核对了[复制和保存](../src/app/toolbox2.rs#L1731-L1757)内容。文件对话框用临时路径替代。未测试系统剪贴板、安装包或传感器。合成数据仅用于排查格式，请勿用于标定。

[检查分压接线方向](ntc-divider.zh-CN.md) · [官网电路工具练习](https://www.zenghi.com/qccom-guides/lab/circuit/)
