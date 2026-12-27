# 隐藏一行 TX，为什么重读日志后 100 毫秒变成了 1 秒？

[English](embedded-debugging-en/34-filtered-copy.md) · [交互实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection#cycle-only-on-one) · [下载样本和离线检查脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection.zip)

同事发来的日志只剩 `start` 和 `done`，两行相隔 1 秒。原窗口却在 `done` 旁显示 100 毫秒。先找中间的 `poll`。

~~~text
2026-11-18 12:00:00.000 RX cycle=1 start
2026-11-18 12:00:00.900 TX poll
2026-11-18 12:00:01.000 RX Cycle=1 done
~~~

[时间差](https://github.com/zenghi/Qccom/blob/affad989de1d596930870c4ecef7161233baa9e9/src/app.rs#L1963-L1967)取缓冲区里的上一条记录。隐藏 TX 后，原窗口仍用 1,000 减 900。把筛选结果另存，再打开只有两行的副本，上一条变成了 `start`，所以这次用 1,000 减 0。两条 RX 的时间戳都没改。

## 选中一行，为什么保存了两行？

1. 在空白离线调试页关闭应答、脚本和录制。使用 UTF-8、文本视图、全部级别，开启「行号」「时间差」和「发送回显」。清除其他筛选条件。按 Ctrl+O「打开日志文件」，只打开一次 [three.log](embedded-debugging-en/samples/filtered-copy/three.log)。等三条记录出现。还会多一条 `##` 打开提示。
2. 按 Ctrl+F 搜 `CYCLE=1`。先观察[只高亮](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection#cycle-find-on-one)的结果，再打开搜索框里的「只看匹配」。它在正文中查找，忽略 ASCII 字母大小写。两条 RX 都能匹配。
3. 点击 `done` 的**行号**，右键选择「复制（含时间戳）」，粘贴到一个新文本文件。应与[单行副本](embedded-debugging-en/samples/filtered-copy/one.log)一致。拖选正文走的是字符选择，可能只复制局部文字。
4. 保持选区，等列表更新后按 Ctrl+S「保存日志」，使用**新文件名**。应得到[两行副本](embedded-debugging-en/samples/filtered-copy/two.log)。在另一个空白调试页打开它，检查 `done` 旁的 `+1.00s`。单行副本没有上一条业务数据可供比较。

[整行复制](https://github.com/zenghi/Qccom/blob/affad989de1d596930870c4ecef7161233baa9e9/src/app.rs#L1850-L1868)只取选区内可见的行。[保存日志](https://github.com/zenghi/Qccom/blob/affad989de1d596930870c4ecef7161233baa9e9/src/app.rs#L3387-L3416)和[复制全部日志](https://github.com/zenghi/Qccom/blob/affad989de1d596930870c4ecef7161233baa9e9/src/app/logx.rs#L1162-L1165)都取整个可见列表。要复制下表中的范围，先点 `start` 的行号，按住 Shift 再点 `done` 的行号。

| 搜索 CYCLE=1，文件名为 three.log | 复制 start 至 done | 保存日志 | 保存后重读 done |
| --- | ---: | ---: | ---: |
| 只高亮，显示 TX | 3 行 | 4 行 | 100 ms |
| [只高亮，隐藏 TX](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection#cycle-find-off-span) | 2 行 | 3 行 | 1.00 s |
| [只看匹配](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection#cycle-only-on-span) | 2 行 | 2 行 | 1.00 s |

前两行多出来的记录是打开提示。文件名也在提示正文里。试试[搜索 three.log](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection#name-only-on-all)。反过来，[搜索 RX](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection#rx-only-on-none)不会命中本例的方向栏。零命中时保存可能写出空文件，请保留原件。

## 试一下相似序号

[官网串口与 MQTT 示例](https://www.zenghi.com/qccom-guides/network/mqtt-serial/#example)用 `seq=1042 temp_c=23.6` 对照读数。我们在[五行模拟日志](embedded-debugging-en/samples/filtered-copy/node7.log)中加入了 10420。[搜索 seq=1042](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection#prefix-only-on-one)会命中两条。把搜索词扩为 [seq=1042 temp_c=](https://qccom-lab.violetgoldfinch1.chatgpt.site/selection#exact-only-on-one)，这份样本就只剩目标行。模拟时间不能用于估计设备或网络延迟。

## 本地比对两个文件

解压样本包，用 Python 3.8+ 运行[检查脚本](embedded-debugging-en/samples/filtered-copy/compare.py)。它只读文件，输出行号、方向、遗漏行数和时间差，不输出消息正文。

~~~sh
python3 compare.py --check
python3 compare.py three.log two.log
python3 compare.py node7.log match-copy.log
~~~

[预期表](embedded-debugging-en/samples/filtered-copy/expected.csv)第二行数据指向源文件第 3 行，跳过 1 行，时间差从 100 变成 1,000 毫秒。每个文件限 16 MiB，使用完整日期、三位毫秒和固定时区。后一份文件须是前一份按原顺序保留的完整记录，允许换行格式不同。多处可能匹配时标为 `ambiguous`。新加入的状态行会导致比对失败，可改用同时含有这些状态行的源缓冲区快照。

已核对 master `affad98`、v3.6.0 预发布版和稳定版 v1.9.7 的文本视图。隔离编译相关 Rust 函数并验证了文件读写与重读。未运行完整 Windows 或 Linux 客户端，也未操作系统剪贴板或串口。
