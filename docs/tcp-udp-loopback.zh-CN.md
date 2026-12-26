# 不接开发板，用 QCCOM 验证 TCP 和 UDP 收到了哪些字节

简体中文 · [English](embedded-debugging-en/04-tcp-udp-loopback.md)

发送栏里出现了 `TCP-41`，对端也收到了吗？在同一台电脑上打开 [QCCOM](https://www.zenghi.com/#download) 和一个 Python 回显服务，对照发送内容、服务端记录和 QCCOM 的接收日志，就能逐字节核实。

## 让电脑充当对端

打开 [echo.py](embedded-debugging-en/samples/network/echo.py)，在 GitHub 点击 **Download raw file** 保存脚本。进入文件所在目录，Windows 运行 `py -3 echo.py`，Linux 运行 `python3 echo.py`。只需 Python 3.8 或更新版本的标准库。

```text
TCP + UDP on 127.0.0.1:9000 | Ctrl+C to stop
```

保留这个终端。脚本只监听本机 IPv4 回环地址，会打印收到的十六进制字节，再把数据原样发回。如果端口已被占用，修改脚本中的 `PORT`，并同步修改以下两项测试的目标端口。

## 给两条连接各发一个标记

- **TCP**　从左侧栏或工具箱（`Ctrl+Shift+B`）打开 TCP。选「客户端」，地址填 `127.0.0.1`，端口填 `9000`，点击连接。
- **UDP**　在工具箱打开 UDP。本地端口选空闲的 `9001`，目标地址填 `127.0.0.1`，目标端口填 `9000`。部分版本的 UDP 接收端会绑定所有本地 IPv4 网络接口。在不可信网络中可只做 TCP 实验。

在每条连接里分别关闭发送回显、定时发送和 HEX 发送，选择「无换行」和「无校验」。用文本模式各发一次下表中的标记，不加引号。

| 连接 | 发送内容 | Python 端应收到的字节 | QCCOM 接收区应显示 |
| --- | --- | --- | --- |
| TCP | `TCP-41` | `54 43 50 2D 34 31` | `TCP-41` |
| UDP | `UDP-42` | `55 44 50 2D 34 32` | `UDP-42` |

先核对终端输出，再看对应连接的 **RX**。TCP 是字节流，一次发送可能分几次读到，多次发送也可能合在一起，按顺序比对字节即可。UDP 保留数据报边界。两种协议可以使用同一个端口号，收发结果要分别验证。

## 英文正常，中文乱码，怎么查？

也可以先在浏览器打开 [QCCOM 串口实验室](https://qccom-lab.violetgoldfinch1.chatgpt.site/#decode)，依次选「GBK 问候」和「UTF-8 问候」，比较字节数，再复制 HEX 到 QCCOM。网页只在浏览器里解码，不会向设备发送数据。

回到 TCP，打开命令栏的 **HEX 发送**，校验选「无」。逐行粘贴下表中的字节并发送，末尾的 `0D 0A` 已经包含回车和换行。先用 **HEX 显示** 核对回包，再切到文本显示，选择对应编码。

| 粘贴到 HEX 发送栏 | 字节数 | 接收编码 | 换行前的文字 |
| --- | ---: | --- | --- |
| `4F 4B 20 C4 E3 BA C3 0D 0A` | 9 | GBK | `OK 你好` |
| `4F 4B 20 E4 BD A0 E5 A5 BD 0D 0A` | 11 | UTF-8 | `OK 你好` |

这里的 `OK` 是样例自带的两个字母。脚本只负责回显，不判断指令是否成功。

- 字节相同，只有中文显示异常，先检查接收编码。切换编码可以重新查看已有日志。
- 文本标记末尾多了 `0D 0A`，检查发送栏的换行设置。
- UDP 在终端有记录，接收区却没显示，检查本地端口和当前查看的连接。

结束时断开两条连接，在 Python 终端按 `Ctrl+C`。

[官网 TCP 与 UDP 图解](https://www.zenghi.com/qccom-guides/network/tcp-udp/) · [中文使用手册](USER_GUIDE.zh-CN.md) · [串口收发实验](serial-debug.zh-CN.md)
