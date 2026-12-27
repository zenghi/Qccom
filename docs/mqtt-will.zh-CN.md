# MQTT 已收到 offline，为什么重新订阅又显示 online？

简体中文 · [English](embedded-debugging-en/55-mqtt-will.md)

一台设备先保留发布了 `online`。它掉线时，观察者 A 收到 `offline`。几秒后，同事 B 订阅相同主题，却收到 `online`。两人看到的都是真实报文。**A 收到的是一次实时更新，B 读到的是服务器仍然保留的旧值。**

[回放这次掉线](https://qccom-lab.violetgoldfinch1.chatgpt.site/will#eof-1-0) · [只打开遗嘱保留](https://qccom-lab.violetgoldfinch1.chatgpt.site/will#eof-1-1) · [正常下线对照](https://qccom-lab.violetgoldfinch1.chatgpt.site/will#explicit-1-0) · [离线包](https://qccom-lab.violetgoldfinch1.chatgpt.site/will.zip)

## 两个开关分别管什么？

- **意外掉线**。在连接前进入「服务器 → 高级设置 → 遗嘱消息」，填写主题和 `offline`，勾遗嘱 QoS 旁的「保留消息」。连接期间无法改动已登记的遗嘱。服务器发现连接丢失后，才会替设备发布这条遗嘱。
- **计划下线**。在底部「发布」栏打开 `QoS 0` 菜单，勾这里的「保留消息」，看到 `QoS 0 · R` 后主动发布 `offline`。等 A 收到，再点「断开连接」。服务器收到 DISCONNECT 后会取消遗嘱。取消普通发布的保留勾选，也不会清除已经保留的值。

以下操作对应 `master` 的 `20db279`。[v1.9.7 客户端配置](https://github.com/zenghi/Qccom/blob/v1.9.7/src/net.rs#L32-L45)没有遗嘱选项，使用这一版时可直接回放或离线复核。

## 在本机复现

用[本机 MQTT 教程](mqtt-tool.zh-CN.md)启动仅监听回环的测试服务器。每轮从空的保留表开始，可重启无持久化的测试实例。清除会话不会清空主题保留值。用三个不同的客户端 ID，在「工具箱 → 通信调试 → MQTT」中连接 `127.0.0.1:18883`。统一使用 MQTT 3.1.1、QoS 0 和 `lab/node/status`。

1. A 先连接并订阅，等日志确认「已订阅」。
2. 设备按上面的方法设置遗嘱，再连接。用底部「发布」栏保留发布单行 `online`，关闭 HEX 和定时发送。等 A 收到它。
3. 先试正常下线。第一次直接断开，第二次先保留发布 `offline` 再断开。每次等服务器处理完设备退出，才用全新的 B 连接并订阅。QoS 0 没有 PUBACK，设备的 TX 日志只说明消息已入队。
4. 意外掉线用上方回放对照。实验关闭设备的 TCP 写端，省略 DISCONNECT。点击「断开连接」会尝试发送 `E0 00`，无法用它模拟该路径。

| 设备退出方式 | 遗嘱保留 | A 在 online 后收到 | 服务器保留值 | B 订阅后收到 |
| --- | --- | --- | --- | --- |
| 直接正常断开 | 开 | 无消息 | online | online |
| TCP 关闭 | 关 | offline | online | online |
| TCP 关闭 | 开 | offline | offline | offline |
| 非保留发布 offline 再正常断开 | 关 | offline | online | online |
| 保留发布 offline 再正常断开 | 关 | offline | offline | offline |
| 零字节遗嘱，TCP 关闭 | 开 | 空消息 | 无 | 无消息 |

**只看两端的订阅记录，第二行和第四行无法区分。** 展开回放里的「查看报文」。第二行设备没有主动发布 `offline`，最后是 `TCP_EOF`。第四行设备发出了首字节为 `30` 的 PUBLISH，随后发送 `E0 00`。本例实时投递首字节是 `30`，新订阅触发的重放是 `31`，均为十六进制。QCCOM 接收窗口只显示主题和内容，无法直接读出这个标志。

[零字节遗嘱](https://qccom-lab.violetgoldfinch1.chatgpt.site/will#eof_empty-1-1)需要勾选遗嘱并填写主题，内容留空。开启遗嘱保留后，它在掉线时清除旧值。A 收到 19 字节的 PUBLISH，其中载荷长为零。B 没有收到重放。底部普通文本框留空则会跳过发送。

## 复核 24 组结果

将 [check_will.py](embedded-debugging-en/samples/will/check_will.py)、[results.tsv](embedded-debugging-en/samples/will/results.tsv) 和 [frames.tsv](embedded-debugging-en/samples/will/frames.tsv) 存到同一目录，或解压离线包。用 Python 3.9 以上版本运行，Windows 也可将 `python3` 换成 `py -3`。

```sh
python3 check_will.py --check
python3 check_will.py --case eof-1-0 --hex
python3 check_will.py --case explicit_live-1-0 --hex
```

编号依次是退出方式、初始发布保留、遗嘱保留，`1` 表示开启。第一条命令应显示 `PASS 24 MQTT QoS 0 traces`。后两组都有 `live=offline:30 stored=online late=online:31`。脚本只读取这些短报文，`-` 表示没有对应记录。

测试使用 [QCCOM Broker](../src/toolbox/broker.rs#L75-L109) 在本机回环完成。另用精简窗口外壳驱动[中英文 MQTT 面板](../src/app/mqtt_ui.rs#L391-L443)与[客户端](../src/net.rs#L573-L603)，核对 34 个会话的设备行为。未运行发行包，也未测真实断网到服务器判定掉线的时间。

[官网 MQTT 教程](https://www.zenghi.com/qccom-guides/network/mqtt/) · [排查多次投递](mqtt-routing.zh-CN.md)
