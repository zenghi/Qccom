# 改线后，为什么接线表里还留着旧线？

简体中文 · [English](embedded-debugging-en/11-wiring-records.md) · [在线对照](https://qccom-lab.violetgoldfinch1.chatgpt.site/wiring#append) · [双语样本和比对脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/f1-wiring.zip)

板端 `U1.D1` 已经改接到转换器的 `T1.RXD`，导出的表里却还能找到 `U1.D1` 和 `T1.TXD` 这一对。**「从电路生成」会追加新的端点对，保留原记录里的旧行。「已接」只控制勾号，所有行都会导出。** 交接前先从当前电路生成一份新记录，再跟旧表对照。

![F1 仅供仿真。把 D1 从 TXD 改到 RXD，共地不动。没有探针时，改线后复用旧记录有三行，新建记录有两行。](embedded-debugging-en/samples/wiring/f1.svg)

## 先看三份表

F1 是 QCCOM 的错接示例编号。**仅在仿真中练习，不要在实物上连接两个 TX 输出。** 表中的数字是导出的接线行数。

| 示例配置 | 改线前 | 改线后沿用旧表 | 改线后另建空表 |
| --- | ---: | ---: | ---: |
| [v1.9.7 的 F1](https://github.com/zenghi/Qccom/blob/v1.9.7/assets/circuit/examples.txt#L741-L747)，无探针 | [2 行](embedded-debugging-en/samples/wiring/before.md) | [3 行](embedded-debugging-en/samples/wiring/append.md) | [2 行](embedded-debugging-en/samples/wiring/fresh.md) |
| [源码 1c1a70e 的 F1](https://github.com/zenghi/Qccom/blob/1c1a70e7398c0f1b333c9617a99d0d7b6201bc15/assets/circuit/examples.txt#L775-L782)，两支探针保持原位 | [4 行](embedded-debugging-en/samples/wiring/probe-before.md) | [6 行](embedded-debugging-en/samples/wiring/probe-append.md) | [4 行](embedded-debugging-en/samples/wiring/probe-fresh.md) |

打开[带探针的旧表](https://qccom-lab.violetgoldfinch1.chatgpt.site/wiring#append-probes)，再切到[新表](https://qccom-lab.violetgoldfinch1.chatgpt.site/wiring#fresh-probes)。两张表都有 `T1.TXD`，因为 `CH1.TIP` 还接在那里。旧表独有的两对是 `U1.D1 ↔ T1.TXD` 和 `U1.D1 ↔ CH1.TIP`。生成接线表时，同一网络可以拆成多行。核对时看完整端点对，单搜 TXD 容易误判。

## 在 QCCOM 复现

1. 在「工具箱」的「电路和接线」分组打开「电路仿真」，在「示例」中选择 F1「TX 接 TX」。加载后若已通电，先点「断电」。保留原有探针和共地线。
2. 在 v1.9.7 的顶栏打开「接线记录」。在 1c1a70e 中也可以从「文件」菜单进入。选「新建记录」，输入没用过的名称，按回车。点「从电路生成」两次，第二次应新增 0 行。点「导出 Markdown」，**把首份导出另存为 `before.md`**。再次导出同名记录会沿用相同文件路径。
3. 回到电路，单击信号线中段将它选中。只拖动转换器一端，从 `T1.TXD` 移到 `T1.RXD`。确认 `U1.D1` 只接向 RXD。若有探针，CH1 仍接 TXD，CH2 仍接 GND。
4. 回到原记录，再点「从电路生成」。无探针时新增 1 行，保留两支探针时新增 2 行。仅勾选与当前电路对应的行，导出并另存为 `append.md`。未勾的旧行依然在文件中。
5. 不改画布，用另一个新名称创建空记录，生成一次，导出为 `fresh.md`。对照两份表，再核实手工添加的行、备注、照片和实际接线。新表不自动继承这些资料。

## 离线找出多余的端点对

解压[样本包](https://qccom-lab.violetgoldfinch1.chatgpt.site/f1-wiring.zip)，在解压目录用 Python 3.8 及以上版本运行[只读脚本](embedded-debugging-en/samples/wiring/compare_logs.py)。

```sh
python3 compare_logs.py append.md fresh.md
python3 compare_logs.py probe-append.md probe-fresh.md
```

两次的 `Old only` 应分别为 1、2，`Current only` 均为 0。脚本单独报告重复行，忽略端点顺序、线色、备注和勾号。可传入两份本地中文或英文原始 Markdown 导出文件，每份不超过 4 MiB。手工记录和探针变化也可能造成差异，核实后再决定保留哪些行。脚本不会修改文件，也不能验证实物连通性或电平兼容性。

以上结果用两个版本的示例构建、布线、接线表生成和导出逻辑离线核对。操作路径按源码与手册确认，未运行完整桌面界面或连接硬件。

[接线记录手册](https://github.com/zenghi/Qccom/blob/1c1a70e7398c0f1b333c9617a99d0d7b6201bc15/docs/USER_GUIDE.zh-CN.md?plain=1#L691-L699) · [生成与导出](https://github.com/zenghi/Qccom/blob/1c1a70e7398c0f1b333c9617a99d0d7b6201bc15/src/circuitview/wiring.rs#L149-L231) · [追加规则](https://github.com/zenghi/Qccom/blob/1c1a70e7398c0f1b333c9617a99d0d7b6201bc15/src/circuitview/wiring.rs#L447-L457) · [官网电路实验](https://www.zenghi.com/qccom-guides/lab/circuit/)
