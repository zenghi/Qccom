# CubeMX 引脚表只搜到一个 LED，为什么 CSV 有四行？

[English](embedded-debugging-en/28-cubemx-pins.md) · [三份 .ioc 和预期 CSV](embedded-debugging-en/samples/cubemx-pins)

想把串口引脚清单发给同事？先看导出的文件。**QCCOM 的搜索框只筛选屏幕上的行。**「复制为 CSV」和「导出 CSV…」都取完整引脚表。「复制 #define」则从整张表挑出带用户标签的引脚，每个生成两行宏。

![在 A 版中搜索 LED，仅高亮的一行匹配。CSV 包含全部四行，BUTTON 和 LED 各生成两行宏。](embedded-debugging-en/samples/cubemx-pins/pins.svg)

## 分清三个计数

下载 [A 版](embedded-debugging-en/samples/cubemx-pins/board-a.ioc)、[B 版](embedded-debugging-en/samples/cubemx-pins/board-b.ioc)和 [C 版](embedded-debugging-en/samples/cubemx-pins/board-c.ioc) 的原始文件，保留三个文件名。这些是为 QCCOM 编写的精简文本样例。无需打开 CubeMX、接线或烧录。

1. 打开 **工具箱 → 固件和芯片 → CubeMX 引脚表**，选取 `board-a.ioc`。文件中的五项包含虚拟项 `VP_SYS_VS_Systick`，解析后有四个引脚。
2. 搜索 `LED`。表里只剩 `PC13-TAMPER-RTC`，搜索框旁仍显示「4 个引脚已配置」。它显示配置总数。
3. 点「复制为 CSV」，粘贴到空白文本页。对照 [A 版 CSV](embedded-debugging-en/samples/cubemx-pins/board-a.csv)，应有一行表头和四行数据。再点「复制 #define」，贴到另一页。结果也有四行，但只描述 BUTTON 和 LED。PA2、PA3 没有用户标签。

| 搜索词 | A 版可见引脚 | 匹配原因 |
| --- | --- | --- |
| `led` | PC13-TAMPER-RTC | 用户标签，忽略大小写 |
| `USART2` | PA2、PA3 | 功能分别为 TX 和 RX |
| `asyn` | PA2、PA3 | 模式为 Asynchronous |
| `PULLUP` | 无 | 搜索检查引脚、功能、标签、模式，跳过上下拉和速度 |

保留 `PULLUP`，即使列表为空，导出后仍能在 PB6 这一行找到 `GPIO_PULLUP`。清空搜索框，界面的「上下拉」列把这个值简写成 `PULLUP`。**只需要串口时**，在导出的 CSV 中按 Signal 列筛选 `USART2_TX` 和 `USART2_RX`，把表头和两行结果复制到新文件，重新打开确认行数。

## 对照三份配置

逐个切换到另一个文件路径，让工具重新读取。每次都保存 CSV 和宏，避免覆盖前一份。先用唯一的用户标签定位 LED，再按 Pin 列对齐同一引脚。

- **A 与 [B](embedded-debugging-en/samples/cubemx-pins/board-b.csv)** 都能搜到一个 LED。A 的两条 LED 宏使用 `GPIOC` 和 `GPIO_PIN_13`，B 改成 `GPIOA` 和 `GPIO_PIN_5`。PA5 排在 PB6 前面，按行号比较容易把 BUTTON 也算成改动。
- **B 与 [C](embedded-debugging-en/samples/cubemx-pins/board-c.csv)** 的四行宏完全相同。CSV 里仍有三处变化。空字段只说明这个样例没有提供该值，不能推断实际电平。

| 引脚 | 列 | B | C |
| --- | --- | --- | --- |
| PA3 | Pull | 空 | `GPIO_PULLUP` |
| PA5 | Speed | `GPIO_SPEED_FREQ_LOW` | `GPIO_SPEED_FREQ_HIGH` |
| PB6 | Pull | `GPIO_PULLUP` | `GPIO_PULLDOWN` |

接线前还要核对原理图、板卡版本和实际初始化代码。可用[逐行对比](https://www.zenghi.com/qccom-guides/engineering/compare/#example)检查两版宏，或用[接线记录练习](https://qccom-lab.violetgoldfinch1.chatgpt.site/wiring#append)检查改线后有没有留下旧连接。

在 Linux 上用 [54914f9 的解析与导出函数](https://github.com/zenghi/Qccom/blob/54914f956dff1d0f71fcf7347ce0c0499a80c1be/src/toolbox/proj.rs#L284-L369)和[搜索表达式](https://github.com/zenghi/Qccom/blob/54914f956dff1d0f71fcf7347ce0c0499a80c1be/src/app/toolbox4.rs#L510-L586)验证了三份样例。按钮传参依据源码核对。未操作桌面剪贴板或实物开发板。
