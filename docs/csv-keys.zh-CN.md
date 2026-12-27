# 传感器读数没变，为什么 QCCOM 比较出两行差异？

[English](embedded-debugging-en/49-csv-keys.md) · [试着切换关键列](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys#bus) · [下载三份 CSV 与复算脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys.zip)

左边的 T1 是 100 mV，右边的 T1 也是 100 mV，比较结果却显示 `+100`。先看右边和它配对的是谁。两份文件都把总线名放在第一列，同一条总线上的 T1 和 T2 恰好换了行。

下面用四个虚构测点复现。三列分别是总线、传感器编号和毫伏读数。这里只比较文件，不需要接开发板。

## 交换两行，再换一个关键列

1. 按 `Ctrl+Shift+M` 打开「比较」。左侧选 [before.csv](embedded-debugging-en/samples/csv-keys/before.csv)，右侧选 [reordered.csv](embedded-debugging-en/samples/csv-keys/reordered.csv)。点击「表格」。
2. 保持默认关键列 `bus`，打开「只看不同」，关闭「按变化排序」。左边第一次出现 I2C1 时是 T1，右边第一次出现时是 T2。两边按出现次序配对，于是第一行算成 `200 − 100 = +100`，第二行算成 `100 − 200 = −100`。
3. 将关键列切到 [sensor](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys#sensor)。现在显示「两张表内容相同」。[关闭「只看不同」](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys#all)，可以逐行核对 T1 到 T4 的对应关系。
4. 左侧文件不变，右侧换成 [changed.csv](embedded-debugging-en/samples/csv-keys/changed.csv)。这次除了换行，T2 还从 200 增至 201。分别试 [bus](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys#plus) 和 [sensor](https://qccom-lab.violetgoldfinch1.chatgpt.site/keys#fixed)。

| 右表 | 关键列 | 不同行数 | 显示的逐行 Δ | 顶部合计 |
| --- | --- | ---: | --- | --- |
| 仅换行序 | bus | 2 | +100、−100 | 隐藏 |
| 仅换行序 | sensor | 0 | 无 | 隐藏 |
| 换行序并给 T2 加 1 mV | bus | 2 | +101、−100 | Δ mV +1 |
| 换行序并给 T2 加 1 mV | sensor | 1 | +1 | Δ mV +1 |

**总差相同，配对仍可能有误。** 四个读数各用一次时，逐行差值之和总是右表总和减左表总和。这里 `sensor` 在每张表里都唯一，且两边同一个编号代表同一个测点。实际日志若反复采样同一设备，还要区分采样时刻或序号。

仅调序就有 24 种排法。保留所有原读数，按 `bus` 配对，其中 12 种显示两行不同，6 种显示四行不同，其余 6 种显示零行不同。按 `sensor` 配对，24 种都显示零行不同。

## 复制差异后怎么核对？

在最后一组按「复制差异（CSV）」，应得到以下内容。第一行是表头，第二行才是发生变化的测点。

```csv
status,bus (L),bus (R),sensor (L),sensor (R),mV (L),mV (R)
changed,I2C1,I2C1,T2,T2,200,201
```

关掉「只看不同」会恢复屏幕上的相同行，复制结果仍只含差异记录和左右原值，不附带 Δ 列。所有记录都相同时只复制表头。

- **编号看起来一样，却分到「只在左侧」和「只在右侧」**。检查关键值首尾空白。比如右表的 `T2` 后多一个空格就会影响配对。
- **提示不同，Δ 却留空**。以 `sensor` 为键，把 `200` 写成 `0200`，单元格文本不同，数值差为零。逐行差值为零时留空，合计为零时顶部隐藏总差。
- **把读数本身当作关键列**。用 `changed.csv` 在 QCCOM 里选 `mV`，会得到「不同 0」「只在左侧 1」「只在右侧 1」。200 和 201 已不能配成一对。

## 离线复算

解压练习包，在目录内用 Python 3.8 或更高版本运行。Windows 可将 `python3` 换成 `py -3`。

```sh
python3 check_keys.py --check
python3 check_keys.py --key bus
python3 check_keys.py --key sensor
python3 check_keys.py --right changed.csv --key sensor --diff
```

[脚本](embedded-debugging-en/samples/csv-keys/check_keys.py)使用标准库，按[240 组记录](embedded-debugging-en/samples/csv-keys/results.tsv)核对 24 种行序、5 种读数状态和 2 个关键列。它只处理表头为 `bus,sensor,mV` 的 UTF-8 逗号分隔文件、整数读数及两边各关键值出现次数相同的情形。它会拒绝缺行或多行导致的键计数不匹配。

核对范围包括[重复键配对](../src/compare/table.rs#L174-L214)、[差值与排序](../src/compareview/table.rs#L72-L93)和[复制逻辑](../src/compareview/table.rs#L273-L302)。测试使用源码摘录与无窗口中英文面板，未运行完整发布包。若要逐行对照配置文件，可看[官网配置比较示例](https://www.zenghi.com/qccom-guides/engineering/compare/#example)。
