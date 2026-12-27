# Why is a header missing when QCCOM says “All present”?

[简体中文](../project-paths.zh-CN.md) · [Try three manifests](https://qccom-lab.violetgoldfinch1.chatgpt.site/paths-en#keil-lab-source-0) · [Download samples and results](https://qccom-lab.violetgoldfinch1.chatgpt.site/paths.zip) · [Browse the fixtures](samples/project-paths/sample)

QCCOM shows zero missing paths, yet GCC reports `lab_gain.h: No such file or directory`. Ask two questions. **Which files does the project list? Which directories does the compiler search for this particular source file?** The answers depend on separate settings.

![All three configurations reach zero missing paths, but no-include still fails the GCC header check.](samples/project-paths/missing.svg)

## Reproduce the zero count

Copy `sample` to a fresh directory with no `$` in its path. Preserve filename case. In **Toolbox → Firmware & chips → Keil / IAR project**, choose [lab.uvprojx](samples/project-paths/sample/lab.uvprojx) or [lab.ewp](samples/project-paths/sample/lab.ewp). Check that the target is `Bench` with 5 files and 2 include directories. These minimal QCCOM reader fixtures work without either IDE.

Work through the rows in order. Both project formats give the same results.

| Change in the copy | Missing paths | GCC check on Core/main.c |
| --- | ---: | --- |
| Open the original fixture | 2 | Missing lab_gain.h |
| Create Generated beside Core | 1 | Missing lab_gain.h |
| Copy restore/scale.c into Generated | 0 | Still missing lab_gain.h |
| Also copy restore/lab_gain.h into Generated | 0 | Pass |

Look at the first zero. The directory and the listed sources exist. [main.c](samples/project-paths/sample/Core/main.c) includes `lab_gain.h`, but the `lab` manifest has no entry for that header. Switch to [listed](samples/project-paths/sample/listed.ewp) at the same step and the count becomes 1. Listing the header lets QCCOM check its existence.

## All files restored? Check the include path

After the last step, open [no-include.ewp](samples/project-paths/sample/no-include.ewp) or [no-include.uvprojx](samples/project-paths/sample/no-include.uvprojx). The header is listed, but only `Core` remains on the search path. [Replay this case](https://qccom-lab.violetgoldfinch1.chatgpt.site/paths-en#iar-no-include-both-0).

Run these two independent GCC commands from the copied folder on Linux. The first fails to find the header. The second restores `-IGenerated` and passes. Both commands check syntax only.

~~~sh
gcc -nostdinc -std=c11 -Wall -Werror -fsyntax-only -DPIN_LAB=1 -ICore Core/main.c
gcc -nostdinc -std=c11 -Wall -Werror -fsyntax-only -DPIN_LAB=1 -ICore -IGenerated Core/main.c
~~~

For a real project, find the failing source in the active target’s `compile_commands.json` and inspect its `-I` flags. You can finish this exercise without writing any database. **Generate compile_commands.json** and **Open in code page** both write the file and can overwrite an existing one. Use a clean copy. To reload an edited manifest, switch to a different path and back.

## Do both sources read the same value?

Keep both restored files. Create `Core/lab_gain.h` in the copy with one line, `#define LAB_GAIN 9`. Leave the [other header](samples/project-paths/sample/restore/lab_gain.h) in Generated at 3. With quoted includes, GCC first looks in the directory of the including file.

~~~sh
gcc -nostdinc -ICore -IGenerated -MM Core/main.c Generated/scale.c
gcc -nostdinc -ICore -IGenerated -E -dM Core/main.c | grep '^#define LAB_GAIN '
gcc -nostdinc -ICore -IGenerated -E -dM Generated/scale.c | grep '^#define LAB_GAIN '
~~~

The first command lists dependencies. The next two show definitions of `9` and `3`, respectively. Both sources pass syntax checks but use different macro values. Trace each source’s dependencies before deciding which definition to keep.

[Replay both headers](https://qccom-lab.violetgoldfinch1.chatgpt.site/paths-en#keil-lab-both-1) · [60 reference cases](samples/project-paths/trace.csv) · [Code navigation on the project website](https://www.zenghi.com/qccom-guides/engineering/en/vscode/#start)

**Scope**  Checked on Linux with QCCOM’s [project reader and JSON generator](https://github.com/zenghi/Qccom/blob/d760aed7e116ee6e092cf4d9df96bfbb233b6424/src/toolbox/proj.rs#L85-L282), [path counters](https://github.com/zenghi/Qccom/blob/d760aed7e116ee6e092cf4d9df96bfbb233b6424/src/app/toolbox4.rs#L415-L435) and GCC 14.2. In the table, `core_header=1` adds the copy with value 9. `absent` means the source is absent and `missing` means the header was not found. No desktop client, IDE, firmware or physical board was run.
