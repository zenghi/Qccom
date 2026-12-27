# One LED in the CubeMX pin table. Why does the CSV contain four pins?

[简体中文](../cubemx-pins.zh-CN.md) · [Three .ioc files and expected CSVs](samples/cubemx-pins)

Before sharing just the UART pins, open the exported file. **Search filters the rows on screen.** QCCOM sends the full pin table to both **Copy as CSV** and **Export CSV…**. **Copy #defines** scans the same full table and writes two lines per pin with a user label.

![Searching for LED on A matches just the highlighted row. All four pins go into the CSV. BUTTON and LED each produce two macros.](samples/cubemx-pins/pins.svg)

## Check three different counts

Download the raw files for [A](samples/cubemx-pins/board-a.ioc), [B](samples/cubemx-pins/board-b.ioc) and [C](samples/cubemx-pins/board-c.ioc). Keep the three filenames. These minimal text samples exercise the QCCOM reader. You can leave CubeMX closed and the board disconnected.

1. Open **Toolbox → Firmware & chips → CubeMX pin table** and select `board-a.ioc`. One of its five entries is virtual, `VP_SYS_VS_Systick`, leaving four pins after parsing.
2. Search for `LED`. Only `PC13-TAMPER-RTC` remains visible. The counter still reads “4 pins configured” because it counts the whole configuration.
3. Click **Copy as CSV** and paste into a blank text document. Expect one header and four data rows, as in [A’s CSV](samples/cubemx-pins/board-a.csv). Paste **Copy #defines** into another document. Those four lines describe only BUTTON and LED. PA2 and PA3 have no user labels.

| Query | Visible pins on A | Why |
| --- | --- | --- |
| `led` | PC13-TAMPER-RTC | Case-insensitive label match |
| `USART2` | PA2, PA3 | Both TX and RX signals match |
| `asyn` | PA2, PA3 | The mode is Asynchronous |
| `PULLUP` | None | Search covers pin, signal, label and mode. It skips pull and speed. |

Leave `PULLUP` in the search box. Even with an empty view, the exported PB6 row contains `GPIO_PULLUP`. Clear the search and the Pull column shows the shorter `PULLUP`. **For a UART-only list**, filter the exported Signal column for `USART2_TX` and `USART2_RX`. Copy the header and the two matching records to a new file and reopen it to check the count.

## Compare three configurations

Switch file paths so the tool reloads the data. Save each CSV and macro list separately. Locate the LED by its unique label, then match rows by Pin to check the settings on each pin.

- **A and [B](samples/cubemx-pins/board-b.csv)** both return one LED. Its macros change from `GPIOC` and `GPIO_PIN_13` to `GPIOA` and `GPIO_PIN_5`. PA5 sorts before PB6, so a line-by-line comparison can make BUTTON look different too.
- **B and [C](samples/cubemx-pins/board-c.csv)** produce four identical macro lines. The CSV still has three differences. A blank field means the sample supplied no value. It tells you nothing about the actual voltage.

| Pin | Field | B | C |
| --- | --- | --- | --- |
| PA3 | Pull | Blank | `GPIO_PULLUP` |
| PA5 | Speed | `GPIO_SPEED_FREQ_LOW` | `GPIO_SPEED_FREQ_HIGH` |
| PB6 | Pull | `GPIO_PULLUP` | `GPIO_PULLDOWN` |

Check the schematic, board revision and initialization code before wiring. Try a [line comparison](https://www.zenghi.com/qccom-guides/engineering/en/compare/#example) for the macros or [check for stale wiring records](https://qccom-lab.violetgoldfinch1.chatgpt.site/wiring-en#append) after a change.

All three samples were checked on Linux using the [parser and exporters at 54914f9](https://github.com/zenghi/Qccom/blob/54914f956dff1d0f71fcf7347ce0c0499a80c1be/src/toolbox/proj.rs#L284-L369) and the [search expression](https://github.com/zenghi/Qccom/blob/54914f956dff1d0f71fcf7347ce0c0499a80c1be/src/app/toolbox4.rs#L510-L586). Button arguments were inspected in source. These checks did not exercise the desktop clipboard or a physical board.
