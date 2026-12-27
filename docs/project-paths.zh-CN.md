# Keil / IAR 工程显示「全部存在」，为什么仍找不到头文件？

[English](embedded-debugging-en/29-project-paths.md) · [在线试三份清单](https://qccom-lab.violetgoldfinch1.chatgpt.site/paths#keil-lab-source-0) · [下载样例和结果](https://qccom-lab.violetgoldfinch1.chatgpt.site/paths.zip) · [浏览样例](embedded-debugging-en/samples/project-paths/sample)

QCCOM 显示「找不到的路径 0」，GCC 却报 `lab_gain.h: No such file or directory`。先对照两份清单。**工程列出了哪些文件？编译出错的那个源文件又能从哪些目录找到头文件？** 这两项可以分别设置。

![三组工程逐步恢复后缺失数均为 0，但 no-include 仍然找不到头文件。](embedded-debugging-en/samples/project-paths/missing.svg)

## 复现一次「全部存在」

把 `sample` 复制到一个路径不含 `$` 的新目录，保留文件名大小写。打开 **工具箱 → 固件和芯片 → Keil / IAR 工程**，选 [lab.uvprojx](embedded-debugging-en/samples/project-paths/sample/lab.uvprojx) 或 [lab.ewp](embedded-debugging-en/samples/project-paths/sample/lab.ewp)。确认目标为 `Bench`，共 5 个文件、2 个头文件目录。样例是供 QCCOM 读取的精简工程片段，无需安装这两个 IDE。

在副本里依次操作。每一步都可以切换同名的两种工程格式，结果应一致。

| 操作 | 找不到的路径 | GCC 检查 Core/main.c |
| --- | ---: | --- |
| 初次打开 | 2 | 缺 lab_gain.h |
| 在 Core 旁创建 Generated 目录 | 1 | 缺 lab_gain.h |
| 将 restore/scale.c 复制到 Generated | 0 | 仍缺 lab_gain.h |
| 再将 restore/lab_gain.h 复制到 Generated | 0 | 通过 |

第三步的 0 很关键。目录和清单中的源文件都在了。[main.c](embedded-debugging-en/samples/project-paths/sample/Core/main.c) 引用了 `lab_gain.h`，但 `lab` 清单没有单列这个头文件。换到 [listed](embedded-debugging-en/samples/project-paths/sample/listed.uvprojx)，同一步会报缺 1 项。把文件列进清单能帮助检查它是否存在。

## 文件齐了，检查搜索目录

完成第四步后切换到 [no-include.ewp](embedded-debugging-en/samples/project-paths/sample/no-include.ewp) 或 [no-include.uvprojx](embedded-debugging-en/samples/project-paths/sample/no-include.uvprojx)。头文件仍在清单里，搜索目录却只剩 `Core`。对照[这一组结果](https://qccom-lab.violetgoldfinch1.chatgpt.site/paths#iar-no-include-both-0)。

在 Linux 上从副本根目录执行这两条独立的 GCC 命令。第一条复现缺少头文件，第二条补回 `-IGenerated` 后通过。两次都只检查语法。

~~~sh
gcc -nostdinc -std=c11 -Wall -Werror -fsyntax-only -DPIN_LAB=1 -ICore Core/main.c
gcc -nostdinc -std=c11 -Wall -Werror -fsyntax-only -DPIN_LAB=1 -ICore -IGenerated Core/main.c
~~~

打开自己的工程时，在当前目标的 `compile_commands.json` 中找到出错源文件的记录，检查 `-I` 参数。练习无需生成文件。「生成 compile_commands.json」和「在代码页打开」都会写出该文件，已有同名文件会被覆盖。若要试，只在干净的副本中操作。修改清单内容后，可先切换到其他路径，再切回以重新读取。

## 两份源码读到同一个值吗？

保持第四步的文件。在练习副本下另建 `Core/lab_gain.h`，只写一行 `#define LAB_GAIN 9`。保留 [Generated 下那份的原始值 3](embedded-debugging-en/samples/project-paths/sample/restore/lab_gain.h)。两个源文件都使用双引号引用，GCC 首先检查各自源文件所在的目录。

~~~sh
gcc -nostdinc -ICore -IGenerated -MM Core/main.c Generated/scale.c
gcc -nostdinc -ICore -IGenerated -E -dM Core/main.c | grep '^#define LAB_GAIN '
gcc -nostdinc -ICore -IGenerated -E -dM Generated/scale.c | grep '^#define LAB_GAIN '
~~~

第一条列出依赖，后两条分别输出 `9` 和 `3` 对应的宏定义。两个源文件都能通过语法检查，实际采用的宏却不同。遇到这种情况，先核实每份源码的依赖路径，再决定应保留哪份定义。

[同名文件回放](https://qccom-lab.violetgoldfinch1.chatgpt.site/paths#keil-lab-both-1) · [60 组记录](embedded-debugging-en/samples/project-paths/trace.csv) · [官网代码导航](https://www.zenghi.com/qccom-guides/engineering/vscode/#start)

**核验范围**　在 Linux 上使用 QCCOM 的[项目解析与 JSON 生成逻辑](https://github.com/zenghi/Qccom/blob/d760aed7e116ee6e092cf4d9df96bfbb233b6424/src/toolbox/proj.rs#L85-L282)、[路径计数表达式](https://github.com/zenghi/Qccom/blob/d760aed7e116ee6e092cf4d9df96bfbb233b6424/src/app/toolbox4.rs#L415-L435)及 GCC 14.2。表中 `core_header=1` 表示新增了值为 9 的副本。`absent` 表示源文件缺失，`missing` 表示头文件未找到。未运行桌面客户端、IDE、固件或开发板。
