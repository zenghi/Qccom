# QCCOM 预览显示 5 包，为什么只看得到 4 包？

简体中文 · [English](embedded-debugging-en/58-send-preview.md)

把第五行的 `E` 换成 `F`，两次预览都写着 **5 包 · 15 字节**，可见的 HEX 也完全相同。接收端却能在第 13 个字节看到 `45` 变成 `46`。预览统计所有非空包，只展开前 4 包，每包最多显示 24 字节。

[改第五行](https://qccom-lab.violetgoldfinch1.chatgpt.site/send-preview#five-serial-crlf-lines) · [在 UTF-8 字符中间截断](https://qccom-lab.violetgoldfinch1.chatgpt.site/send-preview#bytes-serial-crlf-lines) · [对比空行](https://qccom-lab.violetgoldfinch1.chatgpt.site/send-preview#gap-serial-crlf-lines) · [离线核对包](https://qccom-lab.violetgoldfinch1.chatgpt.site/send-preview.zip)

以下步骤按 [master 的预览代码](../src/app/send_preview.rs#L12-L104)和 [v3.6.0 预发布源码](https://github.com/zenghi/Qccom/blob/de8721d6a72b2f88eaaaf0b79be8bdd64dfacfe0/src/app/send_preview.rs#L12-L104)复核。[v1.9.7](https://github.com/zenghi/Qccom/releases/tag/v1.9.7) 源码中未找到相同的预览菜单。

## 不连接设备，先比较两份预览

1. 使用[普通命令栏](../src/app.rs#L3589-L3703)。关闭终端模式、HEX 和定时发送，选择串口、UTF-8 和 CRLF。点 `¶` 开启多行输入，打开 **逐行**。窗口较窄时可在 **发送选项** 或 **⋯** 中找到多行输入、逐行和预览。
2. 粘贴以下五行。用 **预览** 查看，无需点击发送或按 Ctrl+Enter。

   ```text
   A
   B
   C
   D
   E
   ```

3. 关闭预览，把最后一行换成 `F`，再打开预览。两次都只列出 `#1` 至 `#4`，下一行是 `…`。关闭逐行，重新打开预览，就能看到这次变化。整段只有 15 字节，能全部显示。

| 第五行 | 逐行 | 总包数 | 总字节 | 预览可见字节 | 组包结果最后 3 字节 |
| --- | --- | ---: | ---: | ---: | --- |
| E | 开 | 5 | 15 | 12 | `45 0D 0A` |
| F | 开 | 5 | 15 | 12 | `46 0D 0A` |
| E | 关 | 1 | 15 | 15 | `45 0D 0A` |
| F | 关 | 1 | 15 | 15 | `46 0D 0A` |

这里每行都有内容。用同一个末行字母时，打开或关闭逐行产生的串口连续字节相同，组包边界和发送时机可以不同。请按设备协议选择发送方式。

## 一个包里也有省略号

重新开启逐行，输入下面两行。第一行先放 23 个数字，再放一个汉字。

```text
12345678901234567890123中
B
```

第一包共 28 字节，预览到 `E4 …` 就停了。完整的「中」是 `E4 B8 AD`，随后是 `0D 0A`。第二包 `42 0D 0A` 全部可见。两包共 31 字节，显示 27 字节。

- 把「中」换成「井」即 `E4 BA 95`。预览仍只到 `E4`。删掉前面一个数字，才看得出 `B8` 和 `BA` 的差别。
- 想同时看到两种省略号，可以把五行示例中的 A 换成上述 23 个数字，去掉汉字，保留 B、C、D、E。共 5 包、37 字节。第一包末尾的 `0D …` 省去了 `0A`，最后独占一行的 `…` 省去了整包 `45 0D 0A`。

## 空行和 MQTT 会怎样改变结果？

输入 A、空行、B，最后再换行一次。`A\n\nB\n` 中的 `\n` 表示实际换行。下表用斜线表示包边界。

| 模式 | 整段 | 逐行 |
| --- | --- | --- |
| 串口 CRLF | `41 0D 0A 0D 0A 42 0D 0A` | `41 0D 0A` / `42 0D 0A` |
| MQTT | `41 0A 0A 42` | `41` / `42` |

多行文本含换行时，逐行会跳过纯空白行，其他行两侧的空格会保留。[MQTT 路径](../src/app.rs#L31-L67)隐藏行尾选项，不自动追加包尾符。合并多行时仍用 LF 分隔。核对 MQTT 时应保留每条消息的边界。

## 用接收记录找第一个差异

解压离线包，或将 [脚本](embedded-debugging-en/samples/send-preview/check_preview.py)、[输入](embedded-debugging-en/samples/send-preview/inputs.tsv)和 [96 组参考结果](embedded-debugging-en/samples/send-preview/cases.tsv)放在同一目录。使用 Python 3.9+。第二条命令以末行 E 为参考，第三条模拟实际收到 F。

```sh
python3 check_preview.py --check
python3 check_preview.py --hex "41 0D 0A 42 0D 0A 43 0D 0A 44 0D 0A 45 0D 0A"
python3 check_preview.py --hex "41 0D 0A 42 0D 0A 43 0D 0A 44 0D 0A 46 0D 0A"
```

最后一条应报告 `offset 12: expected 45, got 46` 并以非零状态退出。换成自己的串口记录时，只保留本次接收的完整 HEX 字节，去掉时间戳、方向和包号。仅看发送预览无法确认对端收到数据。

验证覆盖中英文无窗口面板和 [QCCOM 组包、发送函数](../src/app.rs#L1232-L1263)。精简测试程序在 Linux 伪终端回读 48 组，在本机 MQTT 代理以 QoS 0、非保留方式回读 48 组。四种底层行尾设置在 MQTT 下都归为无行尾。未实测发布安装包、实体串口或远程代理。

[官网短帧预览](https://www.zenghi.com/qccom-guides/serial/xcom/#start) · [官网 UTF-8 和换行对照](https://www.zenghi.com/qccom-guides/serial/sscom/#example)
