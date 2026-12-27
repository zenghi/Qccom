# 串口读数 17，MQTT 却是 27，为什么 QCCOM 复测也通过？

[English](embedded-debugging-en/30-mqtt-retest.md) · [直接试这组读数](https://qccom-lab.violetgoldfinch1.chatgpt.site/retest#changed-prefix-equal) · [下载两份模板和 Python 示例](https://qccom-lab.violetgoldfinch1.chatgpt.site/retest.zip)

串口规则 `+CSQ: *` 接受任意非空后缀。MQTT 则把实际正文和单独填写的期望值 `{"csq":27}` 逐字节比较。两条规则都通过，也无法证明两个读数相等。已知完整回包时，[换成固定行规则](https://qccom-lab.violetgoldfinch1.chatgpt.site/retest#changed-strict-equal)就能发现 27 变成了 17。

## 用两份模板复现

从空白的手动复测页开始，保留已有工作。全程无需串口设备、AI 服务或 MQTT 代理。[v1.9.7 稳定版](https://github.com/zenghi/Qccom/releases/tag/v1.9.7)源码中未见此模块，使用该版本的读者可以直接做网页实验或运行文末脚本。

1. [v3.6.0](https://github.com/zenghi/Qccom/blob/de8721d6a72b2f88eaaaf0b79be8bdd64dfacfe0/docs/USER_GUIDE.zh-CN.md?plain=1#L320-L327) 在 AI 普通问答中点「＋」，选「本机工具」里的「自动复测」。[0bf59a7 的手册](https://github.com/zenghi/Qccom/blob/0bf59a7d779f88e76e70acfa3882378cd6baf49d/docs/USER_GUIDE.zh-CN.md?plain=1#L180-L187)中，入口是「AI → 自动复测」。先点「28 B 示例」。手动模式下这一步会重置测试模板，请先做。让接收样本保持 HEX，断言选「按行匹配」。
2. 在「测试模板」中点「载入模板」，选择 [prefix.json](embedded-debugging-en/samples/mqtt-retest/prefix.json)。展开「对照 MQTT 消息」，确认 Topic 为 `bench/01/csq`，期望消息全文为 `{"csq":27}`。这两个 JSON 文件只含查询和断言等设置，样本需另填。
3. 在「离线 MQTT 实际消息」依次输入下表前四行的正文，不要复制代码标记。每次只点「运行离线断言」。摘要里的 `RX @ [9]` 表示串口匹配从第 10 个字节开始，偏移从 0 计算。
4. 在样本 HEX 中找 `3A 20 32 37 2C`，只把 `32` 改为 `31`，让 `27,99` 变成 `17,99`。将实际 MQTT 消息改回第一行。重新运行。
5. 保留修改后的样本，载入 [fixed.json](embedded-debugging-en/samples/mqtt-retest/fixed.json)，核对实际消息并再运行一次。固定行断言为 `+CSQ: 27,99`。无需设备授权。

| 模板与串口数值 | 实际 MQTT 消息 | 正文 UTF-8 字节数 | RX 命中 | 结果 |
| --- | --- | ---: | --- | --- |
| 前缀 · 27 | `{"csq":27}` | 10 | [9] | 通过 |
| 前缀 · 27 | `{"csq": 27}` | 11 | [9] | MQTT 消息不匹配 |
| 前缀 · 27 | `{"csq":17}` | 10 | [9] | MQTT 消息不匹配 |
| 前缀 · 27 | `{"csq":27.0}` | 12 | [9] | MQTT 消息不匹配 |
| 前缀 · 17 | `{"csq":27}` | 10 | [9] | 通过 |
| 固定行 · 17 | `{"csq":27}` | 10 | 无 | 未匹配第 1 条断言 |
| 固定行 · 17 | `{"csq": 27}` | 11 | 无 | 未匹配第 1 条断言 |

**排查顺序**　串口行断言失败时，会在比较 MQTT 之前返回。命中了串口行且提示 MQTT 不匹配，就对照实际正文的 UTF-8 字节。第 2 行的正文在偏移 7 处多了一个空格，虽能解析成相同对象，全文比较仍会失败。第 3 行与期望等长，字节内容不同。

**怎样关掉对照？** 一起清空 Topic 与期望消息。清空其中一个会被配置检查拒绝。Topic 必须是具体名称，订阅用的 `bench/+/csq` 和 `bench/#` 在这里无效。离线框没有第二个主题输入，换成另一个合法主题仍能用相同正文得到相同结果。离线通过不能证明实际来源、订阅生效或设备状态。

## 怎样读离线报告？

把串口样本改回 `32`，载入前缀模板。[给实际消息加一个空格](https://qccom-lab.violetgoldfinch1.chatgpt.site/retest#normal-prefix-space)。在偏移 7 处，期望是 `0x32`，实际是 `0x20`。换成 `{"csq":17}` 时，这里是 `0x31`。可用[官网 MQTT 练习](https://www.zenghi.com/qccom-guides/network/mqtt/#labentry)核对三条正文的长度。

接着保留主题和期望值，只清空实际消息，重新运行。在[预览报告](https://github.com/zenghi/Qccom/blob/0bf59a7d779f88e76e70acfa3882378cd6baf49d/src/app/studio/retest.rs#L922-L940)中找 `mode = "offline"`。即使这次失败，首条记录仍有 `mqtt_observed = true` 和 `assertion_offsets = [9]`，而 `mqtt_utc_us` 为空。手动提供的空样本也会被记录。把实际正文改回期望值，`passed` 变为真，`query_passed` 和 `device_verified` 仍为假。

## 在本地核对 72 组样本

把 [compare.py](embedded-debugging-en/samples/mqtt-retest/compare.py) 和 [results.csv](embedded-debugging-en/samples/mqtt-retest/results.csv) 放在同一目录，在该目录用 Python 3.8 或更高版本运行。

~~~sh
python3 compare.py --rx changed --pair equal
python3 compare.py --rx changed --rule strict --pair equal
python3 compare.py --pair space
python3 compare.py --check
~~~

脚本只模拟这批样本。`rx_hit` 是串口回包的命中偏移，`first_diff` 是两份消息正文的首个差异偏移，都从 0 开始按字节计。串口断言失败时，[程序会提前返回](https://github.com/zenghi/Qccom/blob/0bf59a7d779f88e76e70acfa3882378cd6baf49d/src/app/studio/retest.rs#L399-L424)，表格仍会单列正文差异供排查。判定逻辑和[报告字段](https://github.com/zenghi/Qccom/blob/0bf59a7d779f88e76e70acfa3882378cd6baf49d/src/app/studio/retest.rs#L246-L278)使用 Linux 环境下单独编译的 Rust 函数核对，未运行桌面界面或连接实机。
