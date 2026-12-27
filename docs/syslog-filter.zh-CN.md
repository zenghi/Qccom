# Syslog 只标了两条 ERR，为什么筛选后还剩三条？

[English](embedded-debugging-en/44-syslog-filter.md) · [逐行看筛选结果](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog#ready) · [下载八条样例、解析结果和检查脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog.zip)

**先看多出的那条有没有级别。** 第 8 条是普通文本，开头没有优先级值 PRI。QCCOM 的级别列显示 `-`，这条消息仍能通过级别筛选。选 ERR 还会保留更紧急的 EMERG、ALERT 和 CRIT。

## 从七条 READY 找到两条设备错误日志

按默认快捷键 `Ctrl+Shift+B`，进入「工具箱 → 服务器和网络 → Syslog 接收」。已有记录时，在「级别」和「过滤（主机、程序、内容）」两个控件里分别设置条件。没有设备时，打开上面的网页直接练习。下表编号对应[原始样例](embedded-debugging-en/samples/syslog-filter/records.txt)中的行号。每次替换搜索框里的全部文字。

| 级别 | 搜索词 | 行数 | 原始行号 |
| --- | --- | ---: | --- |
| 全部 | [READY](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog#text) | 7 | 1–6、8 |
| ERR | [READY](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog#ready) | 3 | 2、4、8 |
| ERR | [node-7](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog#host) | 2 | 2、4 |
| 全部 | [ERR](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog#label) | 0 | 无 |

第 8 行的主机采用示例来源地址 `192.0.2.7`，程序列为空，内容是完整的 `sensor[42]: READY`。换成 `node-7` 能在这组样例里排除它。其他日志也可能在正文中提到主机名，排查时请核对「主机」列。

搜索框会把主机、程序、内容用空格拼起来，转成小写后匹配连续文字。它不查级别和接收时间。所以直接搜 `ERR` 找不到这两条。把级别切回「全部」，试试 `sensor READY`，它会跨列匹配前五行。搜 [`[42]`](https://qccom-lab.violetgoldfinch1.chatgpt.site/syslog#pid) 却只剩第 8 行，前两行的进程号在解析时就被去掉了。

**恢复列表时，选择「全部」并删掉搜索词。** 「清空」会移除所有接收记录，包括被隐藏的行，原有筛选条件仍在。

## 同一句 READY，级别从哪里来？

```text
<134>Dec 27 16:00:00 node-7 sensor[42]: READY
<131>Dec 27 16:00:00 node-7 sensor[42]: READY
```

将 PRI 除以 8，商是设施号，余数决定级别。两条的设施号都是 16。第一条余 6，显示 INFO。第二条余 3，显示 ERR。第 5 行的 `<14>` 也余 6，设施号为 1。保留原始前缀，才能核对发送方为消息标了什么级别。

解压后进入样例目录，运行 [filter_syslog.py](embedded-debugging-en/samples/syslog-filter/filter_syslog.py)，只需要 Python 3.8 或更新版本。脚本读取固定的[解析结果](embedded-debugging-en/samples/syslog-filter/results.tsv)，按顺序检查级别和文字。`--why` 会列出每行保留或排除的原因。

```sh
python3 filter_syslog.py --level ERR --query READY --why
python3 filter_syslog.py --level ERR --query node-7
```

已对照 [v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) 和 [v3.6.0 预发布版](https://github.com/zenghi/Qccom/releases/tag/v3.6.0) 的[解析](https://github.com/zenghi/Qccom/blob/5a59eb282c9158d5380df1cc830719b9dba84b92/src/toolbox/syslog.rs#L71-L137)与[筛选逻辑](https://github.com/zenghi/Qccom/blob/5a59eb282c9158d5380df1cc830719b9dba84b92/src/app/toolbox2.rs#L441-L475)。网页和脚本演示单次筛选。无窗口 egui 实测中，选 EMERG 后下一帧会回到「全部」。本例使用内存中的合成消息，未启动网络服务或桌面安装包。列表里完全没有记录时，可参考[官网的 UDP 收端检查](https://www.zenghi.com/qccom-guides/network/tcp-udp/#start)。Syslog 接收器本身不会回显。
