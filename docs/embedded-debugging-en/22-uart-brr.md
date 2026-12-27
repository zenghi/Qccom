# Why does an STM32F1 set to 115200 baud transmit at 57600?

[简体中文](../uart-brr.zh-CN.md) · [Offline calculator](samples/baud/baud.py) · [60 test cases](samples/baud/rates.csv)

Suppose you move boot logging from USART1 to USART2. The firmware still asks for 115200 baud, but you can only read the log at 57600. Check **the peripheral clock feeding the new port and the BRR register after initialization**. In this example, the clock halved while the divider stayed the same.

## Recreate the change in QCCOM

Use asynchronous mode with 16× oversampling on an STM32F103xB. Assume PCLK2 runs at 72 MHz and PCLK1 at 36 MHz. [This STM32F1 HAL revision](https://github.com/STMicroelectronics/stm32f1xx-hal-driver/blob/a56ee24aeeff053494f33c4e8fc9598cf569f0d0/Src/stm32f1xx_hal_uart.c#L3774-L3795) uses PCLK2 for USART1 and PCLK1 for USART2. Check your own clock tree. The CPU and timer clocks can differ from the USART clock.

1. Open **Toolbox → Calculators → Baud calculator**. Enter `115200` for **Baud rate**.
2. Enter `72M` for **Clock**, then change it to `36M`. Read **STM32 BRR (OVER16)** each time. The calculator has no access to the board's registers.
3. Compare the result with the BRR you read after initialization. The last row below shows what happens if the port keeps the old divider.

| Case | Peripheral clock | BRR | Calculated baud | Error from 115200 |
| --- | ---: | --- | ---: | ---: |
| USART1, QCCOM and HAL agree | 72 MHz | `0x0271` (625) | 115200.0 | +0.00% |
| USART2, QCCOM | 36 MHz | `0x0139` (313) | 115016.0 | −0.16% |
| USART2, F1 HAL | 36 MHz | `0x0138` (312) | 115384.6 | +0.16% |
| USART2, old divider | 36 MHz | `0x0271` (625) | 57600.0 | −50.00% |

For this sampling mode, **baud = peripheral clock in Hz / the full BRR value as an integer**. With BRR still at 625, 36,000,000 / 625 gives exactly 57600. If you read 312 or 313, the difference of one count cannot explain a twofold change. Check the actual clock and whether startup code reconfigures the port.

## Why can you see either 312 or 313?

- [QCCOM](https://github.com/zenghi/Qccom/blob/481f5685324ad621415636a35d6e598e1f083213/src/toolbox/baud.rs#L13-L28) divides 36,000,000 by 115200. The result is 312.5. It rounds a positive tie up to 313.
- [The F1 HAL macro](https://github.com/STMicroelectronics/stm32f1xx-hal-driver/blob/a56ee24aeeff053494f33c4e8fc9598cf569f0d0/Inc/stm32f1xx_hal_uart.h#L866-L874) first truncates 312.5 / 16 from 19.53125 to 19.53. It scales the fractional part back up. The result, 0.53 × 16 = 8.48, rounds to 8. The register holds 19 × 16 + 8 = 312.

**Try changing only the target.** With the clock at 36 MHz, type `115148`, `115149`, `115200` and `115201` in turn. QCCOM returns 313, 313, 313 and 312. The HAL calculation in the script gives 313, 312, 312 and 312. We checked every integer target from 115100 to 115300. The two results differed only from 115149 through 115200 inclusive.

## Check the edges of one 0x55 byte

![Non-inverted 8N1. From the falling start edge to the rising edge that begins the stop bit, nine bits take 78.25, 78.00 or 156.25 microseconds for BRR 313, 312 or 625 at 36 MHz.](samples/baud/uart-55.svg)

On a standalone test board, have the board's TX send one byte, `0x55`, using non-inverted 8N1, least significant bit first. On a scope or logic analyzer, measure from the falling start edge to the rising edge at the beginning of the stop bit. This covers **nine bit periods**. The whole frame takes ten. Divide 9,000,000 by the measured interval in microseconds to estimate the baud rate.

It is easy to distinguish about 156 µs from about 78 µs. The two neighboring dividers differ by just 0.25 µs over this interval. Allow for sampling resolution and clock error. Host log timestamps cannot measure bit width. Use the [two-reset boot log exercise](https://www.zenghi.com/qccom-guides/serial/en/putty/) to check whether the raw bytes repeat. If the bytes are correct but the text looks wrong, [compare character encodings](https://qccom-lab.violetgoldfinch1.chatgpt.site/en#decode).

## Reproduce offline

From the [sample folder](samples/baud/), run these commands with Python 3.8 or later. Supply the clock in integer Hz and the target baud rate. The optional `--brr` takes a decimal value or hex with a `0x` prefix.

```sh
python3 baud.py 36000000 115200 --brr 0x0271
python3 baud.py 36000000 115149
python3 baud.py > reproduced.csv
```

With no arguments the script prints five clocks × twelve common rates. Of the 60 cases, 42 agree, four differ by one count, and 14 fall outside the 16× range and show `NA`. For example, try `8M` and `921600`. QCCOM omits the OVER16 row and displays a dash on the corresponding shortcut.

We ran the QCCOM Rust module and the cited C macros on Linux. We did not run the desktop UI or measure a board. The diagram shows calculated times. Divider error alone cannot predict communication reliability. Both clocks, frame format and receiver tolerance matter. See the [STM32F103xB register definitions](https://github.com/STMicroelectronics/cmsis-device-f1/blob/c8e9a4a4f16b6d2cb2a2083cbe5161025280fb22/Include/stm32f103xb.h#L9463-L9514) and [QCCOM display code](https://github.com/zenghi/Qccom/blob/481f5685324ad621415636a35d6e598e1f083213/src/app/toolbox.rs#L898-L956).
