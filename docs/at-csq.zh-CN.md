# AT+CSQ 离线检查通过，为什么实时复测还在等？

[English](embedded-debugging-en/12-at-csq.md) · [下载六份 BIN、示意图和 Python 脚本](https://qccom-lab.violetgoldfinch1.chatgpt.site/at-csq.zip)

打开[样本 A 的前 16 字节](https://qccom-lab.violetgoldfinch1.chatgpt.site/csq#A-pair-16)。接收区里已经有 `+CSQ: 27,99\r\nOK\r`。离线检查找到了两行，实时按行匹配还在等。按一次 **+** 收到[第 17 个字节](https://qccom-lab.violetgoldfinch1.chatgpt.site/csq#A-pair-17)，两边都通过。刚补上的字节是 LF（`0A`）。

再试[样本 D](https://qccom-lab.violetgoldfinch1.chatgpt.site/csq#D-pair)。开头多了一行 `OK`。离线检查能找到偏移 4 的读数和偏移 17 的第二条 `OK`。实时按行匹配只检查到**第一条以 LF 结尾的完整 OK 行**，因此找不到读数。遇到这种情况，先检查采集片段是否混入了上一条指令的结束行。

![A 和 D 的按行匹配范围，虚线标出实时匹配结束的位置](embedded-debugging-en/samples/csq/first-ok.svg)

## 在 QCCOM 中复现离线结果

以下菜单对应 [3.2.0 源码的使用手册](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/docs/USER_GUIDE.zh-CN.md?plain=1#L165-L171)。下载版如无“自动复测”，可直接用下文脚本。整个练习无需连接串口、配置模型或发送命令。

1. 直接进入 **AI → 自动复测**，窄窗口可从“更多”进入。独立使用该页，在 **离线复测** 中点击 **28 B 示例** 恢复默认模板。保持 MQTT 主题和期望内容为空。
2. 点击 **运行离线断言**。内置样本含指令回显，预期显示“通过”、`RX 28 B` 和 `RX @ [9]`。偏移从 0 开始计算。
3. 保留 **按行匹配**，将接收样本的输入格式设为 **HEX**。从[样本清单](embedded-debugging-en/samples/csq/csq.hex.txt)任取一行，去掉开头的 A–F 标签，只复制后面的十六进制字节，替换整个输入框。也可从下载包中选一个 BIN，通过“原始文件”加载。直接加载清单会把字母和空格也读进来。
4. 先用默认规则 `+CSQ: *` 运行一次。冒号后有一个空格，星号要求后面至少还有一个字符。再把断言换成下面两行，重新运行。两行须按顺序匹配，中间可以间隔其他行。

```text
+CSQ: 27,99
OK
```

完整样本 A 没有指令回显，两行命中位置应为 `RX @ [0, 13]`。到这里就可以结束。实机回放会涉及设备写入，不在本练习范围内。

## 六段回复的对照结果

实时列模拟一次轮询，假设写入已确认、尚未超时、未启用 MQTT 断言。每次调整字节数都从一份独立快照开始。两种检查都会先检查当前数据中的设备错误。

| 样本 | 字节数与变化 | 离线默认 | 离线两行 | 实时默认 | 实时两行 |
| --- | --- | --- | --- | --- | --- |
| A | 17，完整回复 | [0] | [0, 13] | [0] | [0, 13] |
| B | 17，先收到 OK | [4] | miss2 | miss1 | miss1 |
| C | 15，末尾只有 OK | [0] | [0, 13] | wait | wait |
| D | 21，读数前后各一条 OK | [4] | [4, 17] | miss1 | miss1 |
| E | 17，数值改为 17,99 | [0] | miss1 | [0] | miss1 |
| F | 20，末行改为 ERROR | device_error | device_error | device_error | device_error |

方括号内是命中的字节偏移。`miss1` 和 `miss2` 分别表示第 1 或第 2 条断言未满足，`wait` 表示仍在等待完整的 OK 行，`device_error` 表示设备错误优先于匹配结果。[样本 E](https://qccom-lab.violetgoldfinch1.chatgpt.site/csq#E-prefix)说明默认规则只能确认前缀后有内容。要验证指定读数，需要把数值写进断言。

## 用 Python 复算

将 [check_csq.py](embedded-debugging-en/samples/csq/check_csq.py) 和 [csq.hex.txt](embedded-debugging-en/samples/csq/csq.hex.txt) 放在同一目录，使用 Python 3.8 或更新版本执行。

```sh
python3 check_csq.py
python3 check_csq.py A --bytes 16
python3 check_csq.py A --bytes 17
python3 check_csq.py D
```

脚本只模拟上述六个 ASCII 样本和两种按行规则。“HEX 完全相等”会比较包括回显和换行在内的整段字节，不能套用首条 OK 的按行边界。样本只用来核对解析结果，无法判断设备状态或信号质量。

[按行匹配与设备错误](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/src/app/studio/retest.rs#L108-L161) · [离线检查](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/src/app/studio/retest.rs#L331-L358) · [实时匹配边界](https://github.com/zenghi/Qccom/blob/be9992cb6564bcaddde295ad7d8fec94c72830f5/src/app/studio/retest.rs#L399-L425) · [官网 HEX 与文本指南](https://www.zenghi.com/qccom-guides/serial/xcom/)
