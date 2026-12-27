# CSV 里的温度峰值还在，为什么图上只剩一条水平线？

[English](embedded-debugging-en/39-csv-columns.md) · [移动峰值试一试](https://qccom-lab.violetgoldfinch1.chatgpt.site/columns#peak-200) · [下载三份 CSV 和核对脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/columns.zip)

先看图例里的**列名**。如果它从 `temp` 变成了 `reference`，图上的 25 是参考值。打开表格末尾，仍能找到温度 60。

## 用三份文件复现

解压样例包。进入 QCCOM 的「代码」页，在欢迎页点「打开文件」或按默认快捷键 `Ctrl+O`。依次打开三个独立的 CSV。若当前是「原文」，切到「表格」。每份文件都有 201 条合成数据，`sample` 从 1 开始，表头不计入数据行。`NA` 表示缺测。

| 文件 | 前 200 条中的有效温度 | 默认列 | 默认列最小 / 最大 / 平均 |
| --- | ---: | --- | --- |
| [A · peak-200.csv](embedded-debugging-en/samples/csv-columns/peak-200.csv) | 160 | temp | 20 / 60 / 20.25 |
| [B · peak-201.csv](embedded-debugging-en/samples/csv-columns/peak-201.csv) | 159 | reference | 25 / 25 / 25 |
| [C · late-peak.csv](embedded-debugging-en/samples/csv-columns/late-peak.csv) | 160 | temp | 20 / 60 / 20.2484 |

1. 在 A 中点 `temp` 表头，曲线消失。再点一次，曲线恢复。
2. [切到 B](https://qccom-lab.violetgoldfinch1.chatgpt.site/columns#peak-201)。只有第 200 和 201 条的温度互换了位置。两份文件的温度列都有 159 个 20、一个 60 和 41 个 `NA`，全列有效温度的平均值都是 20.25。但 B 的前 200 条只有 79.5% 能解析成数值，点击 `temp` 也无法选中这一列。
3. [切到 C](https://qccom-lab.violetgoldfinch1.chatgpt.site/columns#late-peak)。与 B 相比，只把第 160 条的 `NA` 改为 20。前 200 条达到 80%，默认又画温度。第 201 条的 60 也参与平均，结果为 `(160 × 20 + 60) / 161 ≈ 20.2484`。

## 核对自己的记录

- **能否选中**取决于[前 200 条数据](https://github.com/zenghi/Qccom/blob/7595acb9cfe9eb0010b6872d6b0c323baf500cfc/src/viewer/csv.rs#L72-L108)。短表按实际条数算，4/5 刚好达标。空白行会跳过，带序号但温度为空的行仍占一个名额。
- **默认画哪列**从第二列起找第一个合格列。第一列符合条件时也能[点击表头手动添加](https://github.com/zenghi/Qccom/blob/7595acb9cfe9eb0010b6872d6b0c323baf500cfc/src/viewer/csv.rs#L142-L176)。最多同时显示四列，满了先取消一列。
- **平均值用哪些数据**由[已选列的全部有效值](https://github.com/zenghi/Qccom/blob/7595acb9cfe9eb0010b6872d6b0c323baf500cfc/src/viewer/csv.rs#L213-L222)决定。保留原始文件，核对列分隔符、单位和缺测标记。把缺测填成 0 会改变统计。若数据来自串口，可[对照原始接收记录检查尖峰](https://www.zenghi.com/qccom-guides/lab/serial-plot/#start)。

在解压目录运行 `python3 check_csv.py --check`（Python 3.8+）可[独立核对这三份样例](embedded-debugging-en/samples/csv-columns/check_csv.py)。脚本只检查固定样例。已复核 [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7)、[v3.6.0 预发布版](https://github.com/zenghi/Qccom/releases/tag/v3.6.0)与上述提交的查看器源码，使用无窗口 egui 测试表头点击。未运行 Windows 或 Linux 桌面安装包。
