# 半帧超时设为 100 ms，为什么 135 ms 还能收齐一帧？

[English](embedded-debugging-en/16-frame-gap.md) · [逐批回放](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame#four-100-4) · [下载离线实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame-gap.zip)

把一帧分四批交给 QCCOM，每批间隔 45 ms。第一批到最后一批用了 135 ms，程序仍能拼好。**半帧超时比较相邻两批的间隔**。只要每次都及时补上数据，帧就能继续拼。

## 只改一个间隔

下列两帧共 14 字节，数值均为十六进制。长度字段只计算负载，整帧长度要再加 4。SUM8 取帧头、长度和负载之和的低 8 位。

| 帧 | 帧头 | 长度 | 负载 | SUM8 |
| --- | --- | --- | --- | --- |
| A | AA 55 | 04 | 41 0A AA 55 | 4D |
| B | AA 55 | 02 | 10 20 | 31 |

A 的负载里也有换行符 `0A` 和帧头 `AA 55`。读到长度后，分帧器会等到收齐 8 字节。试着在 A 的末字节 `4D` 前切开，第二批一并送入 `4D` 和 B。

| 第二批到达前的间隔 | 判断用的整毫秒 | 接收区应看到的内容 |
| --- | ---: | --- |
| [100 ms](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame#100-100-2) | 100 | A、B 分别通过校验 |
| [100.999 ms](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame#100.999-100-2) | 100 | A、B 仍通过校验 |
| [101 ms](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame#101-100-2) | 101 | A 的前 7 字节、单独的 4D、完整 B，共三行 |

![相隔 100 ms 时 4D 补齐 A。相隔 101 ms 时前七字节和 4D 分成两行，均未校验。](embedded-debugging-en/samples/frame/gap.svg)

程序先截去间隔的小数部分，再判断是否**严格大于**阈值。101 ms 时，前两行都没有校验结果。把阈值恢复为默认的 200 ms，再回放一次，两帧都能拼好。

## 缓冲区里还留着什么？

- [只收到前 7 字节](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame#hold-100-1)。保持接收，关闭录制，不做其他操作。分帧器要等下一批到达才检查间隔，等到 101 ms 并不会自动输出残片。
- [第 101 ms 单独补上 4D](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame#tail-100-2)。旧的 7 字节成为一行，`4D` 暂时留在缓冲区。点选第 3 批，B 在第 102 ms 到达，分帧器找到新帧头，才把它前面的 `4D` 单独列出。
- [把 4D 改成 4C](https://qccom-lab.violetgoldfinch1.chatgpt.site/frame#bad-100-1)，一次交给程序。A 收齐了，但 SUM8 算出的是 `4D`，这一行会显示「校验错误」。B 仍通过。

## 用 QCCOM 做一次本机回环

1. 在日志工具栏点 **更多（⋯）→ 帧格式…**，开启 **按帧格式分帧**。也可在侧边栏的「显示」里找「协议分帧」，3.3.0 源码中的「显示」位于「更多」下。
2. 帧头填 `AA 55`，帧长选 **看长度字段**。偏移填 `2`，字节数填 `1`，整帧长度设为 **长度字段的值 + 4**。校验和选 **SUM8**，半帧超时改为 **100 ms**。保持 HEX 视图、显示所有级别，关闭录制和自动发送。另一个「空闲分帧」选项与本实验无关。
3. 保存 [frame_gap.py](embedded-debugging-en/samples/frame/frame_gap.py)。在脚本目录用 Python 3.9 或更高版本运行下面的命令。前两条完全离线。后三条一次执行一条，脚本会打印本机地址，等待连接至多 120 秒。
4. 在 QCCOM 选 **TCP → 客户端**，地址填 `127.0.0.1`，端口填脚本打印的数字，点 **连接**。无需发送。只看接收行，忽略断开提示。若进入等待重连，先点「取消重连」，再运行下一条命令并填入新端口。要清除旧残片，关闭并重新开启「按帧格式分帧」。

```sh
python3 frame_gap.py
python3 frame_gap.py --csv > my-trace.csv
python3 frame_gap.py --serve whole --port 0
python3 frame_gap.py --serve late --port 0
python3 frame_gap.py --serve bad --port 0
```

`whole` 发两帧，`late` 在第 7 和第 8 字节之间等待约 500 ms，`bad` 只改动 A 的校验字节。TCP 可能合并或拆开数据，一次发送不保证对应一次接收。超时前暂存的字节可能与后续数据同时成行，日志行之间的时间差无法还原接收间隔。临界值请用离线回放核对。

[参考表](embedded-debugging-en/samples/frame/trace.csv)按场景、阈值和批次列出**截至这一批的所有接收行**及未输出的缓存。`PARTIAL` 和 `PREFIX` 分别标记超时残片和帧头前的数据，两者均未校验。`PENDING` 仍在缓存。`PASS` 和 `FAIL` 表示本例开启 SUM8 后的结果。这些英文标签仅用于教学。

验证使用了 [v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/src/logbuf.rs#L236-L257) 与 [3.3.0 源码快照](https://github.com/zenghi/Qccom/blob/73914ba2ef98812b6b8db83b0353577ca4b0795f/src/logbuf.rs#L410-L430)的分帧逻辑、[帧提取](https://github.com/zenghi/Qccom/blob/73914ba2ef98812b6b8db83b0353577ca4b0795f/src/logbuf.rs#L544-L600)和 [SUM8](https://github.com/zenghi/Qccom/blob/73914ba2ef98812b6b8db83b0353577ca4b0795f/src/checksum.rs#L47-L76)。离线模型只覆盖这些短帧。已用 Python 客户端核对回环字节流，未运行完整桌面程序或测量串口引脚。

[官网串口调试指南](https://www.zenghi.com/qccom-guides/serial/xcom/) · [按请求编号追踪日志](log-context.zh-CN.md)
