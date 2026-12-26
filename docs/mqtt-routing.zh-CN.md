# MQTT 三条订阅命中，QCCOM 为什么显示 →2？

[English](embedded-debugging-en/19-mqtt-routing.md) · [交互实验](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#overlap-1) · [离线样本](https://qccom-lab.violetgoldfinch1.chatgpt.site/mqtt-routing.zip)

本练习无需启动服务器。若 QCCOM 内置服务器已运行，打开 **工具箱 → 服务器和网络 → MQTT 服务器**。左侧「客户端」列出各连接的订阅，右侧「消息」显示最近的发布。看到 `lab/A/temp  q1  →2` 时，先按客户端把命中的订阅分组。**→2 表示这次发布成功写入了两个客户端的发送队列。** 要确认接收结果，还需查看各客户端的接收记录。

## 跟踪一条消息

打开[初始样本](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#overlap-1)。模拟发布一条非保留消息，主题为 `lab/A/temp`，发布 QoS 为 1。四个模拟客户端的队列都可写。

| 客户端 | 已订阅的过滤器及 QoS | 命中条数 | 入队结果 |
| --- | --- | ---: | --- |
| A | `lab/#` 0 和 `lab/+/temp` 1 | 2 | 一份，QoS 1 |
| B | `#` 0 | 1 | 一份，QoS 0 |
| C | `$SYS/#` 1 | 0 | 未入队 |
| D | `lab/+` 1 | 0 | 未入队 |

![三条命中的订阅中，两条属于 A。A 入队一份 QoS 1，B 入队一份 QoS 0。](embedded-debugging-en/samples/topics/overlap.svg)

QCCOM 内置服务器为每个连接取命中订阅的最高 QoS，再与发布 QoS 和上限 1 取最小值。A 的两条订阅合为一次入队，B 的 QoS 0 同样计数。其他服务器对重叠订阅的处理可能不同。

## 每次只改一个条件

| 从初始样本出发 | 命中 | A | B | 消息栏 |
| --- | ---: | --- | --- | --- |
| [保留全部订阅](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#overlap-1) | 3 | QoS 1 | QoS 0 | `q1 →2` |
| [关掉 A 的 lab/+/temp](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#overlap-1-29) | 2 | QoS 0 | QoS 0 | `q1 →2` |
| [关掉 B 的 #](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#overlap-1-27) | 2 | QoS 1 | — | `q1 →1` |
| [发布 QoS 改为 0](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#overlap-0) | 3 | QoS 0 | QoS 0 | `→2` |

前两行的消息栏完全相同，A 的出站 QoS 却变了。消息旁的 `q1` 表示发布 QoS。发布 QoS 为 0 时，消息栏省略等级标记。内置服务器面板的「发布」按钮固定用 QoS 1，实验中的 QoS 0 模拟来自客户端的发布。

## 哪个斜杠改变了匹配结果？

- [lab](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#root-1) 与 [lab/](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#slash-1) 都命中 `lab/#`。后者多了一个空层级，所以 D 的 `lab/+` 也能命中。
- 比较 [lab/temp](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#two-1) 和 [lab//temp](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#empty-1)。第二种写法里，`+` 可以匹配两个斜杠之间的空层级，A 的 `lab/+/temp` 生效，D 不再匹配。
- [$SYS/status](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#system-1) 以 `$` 开头，B 的 `#` 跳过它，C 的 `$SYS/#` 能匹配。换成 [lab/$SYS/temp](https://qccom-lab.violetgoldfinch1.chatgpt.site/topics#middle-1)，`$` 出现在中间层，A 和 B 都能匹配。这些是合成主题。

## 离线复算

将 [routes.py](embedded-debugging-en/samples/topics/routes.py) 和 [examples.csv](embedded-debugging-en/samples/topics/examples.csv) 放在同一目录。使用 Python 3.9 或更高版本，无需第三方包。

```sh
python3 routes.py > result.csv
python3 routes.py --mask 29 > without-second-filter.csv
python3 routes.py --all > all.csv
```

第一份输出对应参考表的 20 行。按第一张表的顺序，A 的 `lab/#` 和 `lab/+/temp` 权值为 1 和 2。B、C、D 的订阅权值分别为 4、8、16。启用的权值相加就是 `mask`，全部启用为 31，关掉第二条为 29。`hits` 是命中的订阅数，A–D 列的 `0` 表示已入队且 QoS 为 0，`-` 表示未入队。`queued` 是成功入队的客户端数。

用 [v1.9.7](https://github.com/zenghi/Qccom/blob/v1.9.7/src/toolbox/broker.rs#L74-L146) 和 [master 快照](https://github.com/zenghi/Qccom/blob/0a5f1ff84cdc22d584fb2be81d7c73373b497eca/src/toolbox/broker.rs#L74-L146) 的匹配与路由代码在内存中核验了 10 个主题 × 2 个发布等级 × 32 组订阅开关。另测队列接收端关闭时，该队列不计入结果。界面描述依据[消息栏源码](https://github.com/zenghi/Qccom/blob/0a5f1ff84cdc22d584fb2be81d7c73373b497eca/src/app/toolbox2.rs#L797-L845)。未运行桌面程序或验证网络传输、确认和重发。晚订阅时的[保留消息回放](https://github.com/zenghi/Qccom/blob/0a5f1ff84cdc22d584fb2be81d7c73373b497eca/src/toolbox/broker.rs#L330-L351)走另一条路径。

[官网 MQTT 实操](https://www.zenghi.com/qccom-guides/network/mqtt/) · [在 QCCOM 客户端收发 JSON](mqtt-tool.zh-CN.md)
