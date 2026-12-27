# 第 257 次重试还是 60 秒，计数器回绕了吗？

[English](embedded-debugging-en/31-retry-backoff.md) · [试试平线](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry#60-60-257) · [只提高一秒](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry#60-61-257) · [下载脚本和示例表](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry.zip)

**回绕了。** QCCOM 的「8 位循环计数」从 0 开始，第 256 次用 255，第 257 次又用 0。如果初始间隔和上限都是 60 秒，两种模式就会画出同一条平线。把上限改为 61 秒，300 行里只有一行能看出区别。

## 只改一个数

1. 在[默认分支手册](https://github.com/zenghi/Qccom/blob/079e91c6c0ebfe6e90ac42559632a2191320fcc1/docs/USER_GUIDE.zh-CN.md?plain=1#L189)对应的版本，打开「AI → 自动复测」。在 [v3.6.0 预发布](https://github.com/zenghi/Qccom/blob/de8721d6a72b2f88eaaaf0b79be8bdd64dfacfe0/docs/USER_GUIDE.zh-CN.md?plain=1#L320-L329)的普通问答中选「＋ → 本机工具 → 自动复测」。v1.9.7 源码中未见此实验，可以用上方网页。
2. 在独立的复测页展开「重试间隔实验」。点「重置」，默认选中「到达上限后停止递增」。切换到「8 位循环计数」，点 `#257`，窗口显示第 250–264 次。只使用本地模拟，无需连接串口或操作下方的[实机回放](https://github.com/zenghi/Qccom/blob/079e91c6c0ebfe6e90ac42559632a2191320fcc1/src/app/studio/retest.rs#L1081-L1097)。
3. 将「初始间隔」从 1 改成 60 秒。原先 30 秒的「间隔上限」会自动升至 60 秒。此时两种模式都提示从第 1 次重试起保持 60 秒。
4. 初值保持 60 秒，只将上限调到 61 秒。循环模式提示第 257 次回落至 60 秒。切换到停止递增模式，从第 2 次起保持 61 秒。点「复制结果」核对下面三行。

~~~csv
attempt,wrapping_s,capped_s
256,61,61
257,60,61
258,61,61
~~~

这是完整表中的节选。`attempt` 从 1 开始，后两列是两种算法的间隔秒数。选哪种模式都能复制两列。网页中选「只差一秒」，展开「粘贴 QCCOM 的『复制结果』」，粘贴带表头的完整 300 行。可把第 257 行中的 60 改为 61 试错，检查器会指出 `wrapping_s` 应为 60。表格在本地比较，不写入分享链接。

**为什么调回 1 秒后仍与默认值不同？** 调低初值会保留现有上限。点「重置」可恢复 1 秒和 30 秒，之后记得再选循环模式。

## 回到上限要等几次？

| 初始 / 上限（秒） | 循环模式 #257 | 循环模式 #262 | 两列重新相同 | 300 个间隔合计相差 |
| --- | ---: | ---: | --- | ---: |
| 60 / 60 | 60 | 60 | 始终相同 | 0 秒 |
| 60 / 61 | 60 | 61 | #258 | 1 秒 |
| 3 / 10 | 3 | 10 | #259 | 11 秒 |
| [1 / 30](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry#1-30-262) | 1 | 30 | #262 | 119 秒 |
| [1 / 3600](https://qccom-lab.violetgoldfinch1.chatgpt.site/retry#1-3600-269) | 1 | 32 | #269 | 39,105 秒 |

默认参数下，第 257–261 次循环间隔分别为 1、2、4、8、16 秒。另一列都是 30 秒，因此少等 `29 + 28 + 26 + 22 + 14 = 119` 秒。表格只累计模拟间隔，不含传输时间，不能用于推断设备固件的重连策略。

## 把差异转成两路波形样本

将 [retry.py](embedded-debugging-en/samples/retry-backoff/retry.py)、[cases.csv](embedded-debugging-en/samples/retry-backoff/cases.csv)、[csv_to_plot.py](embedded-debugging-en/samples/retry-backoff/csv_to_plot.py) 和 [example.csv](embedded-debugging-en/samples/retry-backoff/example.csv) 放在同一目录。使用 Python 3.8 或更高版本，无需额外依赖。

~~~sh
python3 retry.py --start 60 --cap 61
python3 retry.py --check
python3 csv_to_plot.py example.csv
~~~

最后一条会输出第 255–259 次的五行样本。中间一行为 `x:60,y:61`，其余四行均为 `x:61,y:61`。[官网波形练习](https://www.zenghi.com/qccom-guides/lab/serial-plot/#example)中的 x 和 y 是两路通道名。这里分别代表循环与停止递增的间隔秒数。相邻两行代表相邻两次重试，时间并不等距。

核对范围包括 Linux 下单独编译的[原始计算函数](https://github.com/zenghi/Qccom/blob/079e91c6c0ebfe6e90ac42559632a2191320fcc1/src/app/studio/backoff.rs#L20-L53)、[复制文本](https://github.com/zenghi/Qccom/blob/079e91c6c0ebfe6e90ac42559632a2191320fcc1/src/app/studio/backoff.rs#L81-L95)与 Python 输出。覆盖 214,230 组合法整数参数，另对照 8 份完整导出文本。未运行桌面应用或实机。
