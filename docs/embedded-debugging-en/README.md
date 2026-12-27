# QCCOM debugging guides

Reproducible examples for embedded developers. The supplied records and files are teaching fixtures. No board, production broker, or downloadable executable is included.

- [Replay a UART capture and compare raw data with its plot](01-serial-replay.md). Includes a 16-line timed log.
- [Find a stale retained MQTT message](02-mqtt-local-debug.md). Uses a Mosquitto broker bound to loopback.
- [Find a UART framing change in two firmware source trees](03-firmware-diff.md). Includes a pair of sample trees.
- [Check TCP and UDP echoes, then decode GBK and UTF-8](04-tcp-udp-loopback.md). Includes a local Python echo server.
- [Trace a timeout across interleaved request IDs](05-log-context.md) · [简体中文](../log-context.zh-CN.md). Compare three searches on an eight-line serial log.
- [Check counters across split serial recordings](06-serial-parts.md) · [简体中文](../serial-parts.zh-CN.md). A read-only Python example checks both file boundaries and the records in each part.
- [Measure PWM pulse width, period and duty cycle](07-vcd-pwm.md) · [简体中文](../vcd-pwm.zh-CN.md). Try four cursor positions on a two-channel VCD trace.
- [Compare two NTC voltage dividers](08-ntc-divider.md) · [简体中文](../ntc-divider.zh-CN.md). Check how the same ADC code can give two different temperatures using a 121-row reference table.
- [Compare parallel I²C pull-ups](09-i2c-pullups.md) · [简体中文](../i2c-pullups.zh-CN.md). Check rise time and sink current across 216 combinations of bus speed, capacitance and resistor count.
- [Compare Intel HEX addresses and BIN offsets](10-intel-hex.md) · [简体中文](../intel-hex.zh-CN.md). Use four tiny files to distinguish a record split, a one-byte change and a 64 KiB move.
- [Find stale connections after rewiring](11-wiring-records.md) · [简体中文](../wiring-records.zh-CN.md). Compare six F1 wiring logs with and without scope probes, then check your own exports offline.
- [Find the end of an AT+CSQ reply](12-at-csq.md) · [简体中文](../at-csq.zh-CN.md). Step through six RX samples to see how an early OK or missing LF affects line matching.
- [Decode two Modbus TCP temperatures](13-modbus-float.md) · [简体中文](../modbus-float.zh-CN.md). Use a read-only loopback simulator to distinguish a word-order mismatch from a missing register or a pair spanning two channels.
- [Check LED current at both tolerance limits](14-led-current.md) · [简体中文](../led-current.zh-CN.md). Compare 24 E24 resistor values and see why the same 360 Ω part passes at ±1% but falls short at ±5%.
- [Compare PWM timer settings at the same frequency](15-timer-pwm.md) · [简体中文](../timer-pwm.zh-CN.md). See why the closest frequency can miss the target duty and when a narrow pulse rounds to zero.
- [Distinguish a partial frame timeout from a bad checksum](16-frame-gap.md) · [简体中文](../frame-gap.zh-CN.md). Replay the same 14 bytes at 100 and 101 ms gaps, then try three local TCP examples.
- [Read the CAN receive period by ID](17-can-period.md) · [简体中文](../can-period.zh-CN.md). Follow a 50 ms gap through a run of 10 ms arrivals and see why the display takes 12 more frames to return to 10 ms.
- [Locate the padding in a C struct](18-struct-layout.md) · [简体中文](../struct-layout.zh-CN.md). Compare 7-, 8- and 12-byte layouts and see how removing two bytes shifts the second record.
- [Trace overlapping MQTT subscriptions](19-mqtt-routing.md) · [简体中文](../mqtt-routing.zh-CN.md). Toggle five subscriptions and compare matching filters, queued copies and outbound QoS.
- [Read the same bytes as CBOR and MessagePack](20-binary-format.md) · [简体中文](../binary-format.zh-CN.md). Compare two interpretations of three bytes and find a map entry that disappears on JSON export.
- [Why did two Protobuf readings of 105 turn into "ii"?](21-protobuf-len.md) · [简体中文](../protobuf-len.zh-CN.md). Compare packed and unpacked fields, then encode the same six bytes four ways with a sample schema.
- [Why does 115200 baud turn into 57600 on an STM32F1?](22-uart-brr.md) · [简体中文](../uart-brr.zh-CN.md). Check the peripheral clock, compare two divider calculations and time nine bits of a 0x55 byte.
- [Why can Auto reject a baud rate at 100% confidence?](23-autobaud.md) · [简体中文](../autobaud.zh-CN.md). Split the same seven bytes across reads and see when to select 14400 baud manually.
- [Why does a 1 KiB array show up as 2048 in a QCCOM CSV?](24-firmware-size.md) · [简体中文](../firmware-size.zh-CN.md). Compare five linker maps to separate Flash, RAM and alignment padding.
- [A symbol disappeared. Did the buffer leave RAM?](25-firmware-symbols.md) · [简体中文](../firmware-symbols.zh-CN.md). Tell a missing ELF symbol from a removed array and trace two changes across six GNU ld maps.
- [Why does a 4 V source read 3.2 V with a 0% divider error?](26-adc-load.md) · [简体中文](../adc-load.zh-CN.md). Compare eight resistor pairs and use the same ADC code to test the effect of a 30 kΩ load.
- [Can a scope range of 1.5 V to 1.5 V hide ripple?](27-pwm-ripple.md) · [简体中文](../pwm-ripple.zh-CN.md). Follow a filtered PWM signal from the solver to the stored trace and the CH2 label.
- [Why does a CubeMX search for one LED export four pins?](28-cubemx-pins.md) · [简体中文](../cubemx-pins.zh-CN.md). Follow one LED across three .ioc files and find three pin settings that change without changing the macros.
- [Why is a header missing when QCCOM says “All present”?](29-project-paths.md) · [简体中文](../project-paths.zh-CN.md). Compare Keil and IAR manifests, trace the include paths and find two different values for the same macro.
- [Can serial 17 and MQTT 27 both pass a QCCOM retest?](30-mqtt-retest.md) · [简体中文](../mqtt-retest.zh-CN.md). Try two offline templates and locate the first payload difference in bytes.
- [A flat line at retry 257. Did the counter wrap?](31-retry-backoff.md) · [简体中文](../retry-backoff.zh-CN.md). Raise a 60-second limit to 61, check 300 rows and turn the single difference into two plot channels.
- [Two channels, one trace. Where did y go?](32-plot-legend.md) · [简体中文](../plot-legend.zh-CN.md). Switch one log direction and compare the hidden channel in two CSV snapshots.
- [Why does a 200 ms gap show up as +0 ms at midnight?](33-replay-clock.md) · [简体中文](../replay-clock.zh-CN.md). Compare timestamps, scheduled waits and byte progress across eight offline logs.
- [Why does a 100 ms gap turn into one second after saving a filtered log?](34-filtered-copy.md) · [简体中文](../filtered-copy.zh-CN.md). Compare a selected row with the saved view and locate missing records offline.
- [Why does searching for 4F 4B in HEX view find a different row?](35-log-views.md) · [简体中文](../log-views.zh-CN.md). Search the same RX messages in three views and reopen copies of ASCII and Chinese text.
- [Why do 18 bytes and 9 bytes look the same in a QCCOM log?](36-ansi-tabs.md) · [简体中文](../ansi-tabs.zh-CN.md). Compare ANSI colors, tabs and spaces in three RX messages and count the bytes in each saved view.
- [Why does QCCOM show 29 for byte 41?](37-converter-input.md) · [简体中文](../converter-input.zh-CN.md). Check what a log selection passes to the data converter and recover the original bytes.
- [Two HEX tools, two bytes each. Which bytes?](38-hex-padding.md) · [简体中文](../hex-padding.zh-CN.md). Compare manual HEX grouping, make byte boundaries explicit and check the order of a Modbus RTU trailer.
- [Why does a CSV temperature peak turn into a flat line?](39-csv-columns.md) · [简体中文](../csv-columns.zh-CN.md). Move one reading across the 200-row boundary and check the default plot and full-column mean.
- [Why did a single OLED pixel move within an 18-byte array?](40-oled-bitmap.md) · [简体中文](../oled-bitmap.zh-CN.md). Compare four scan modes, bit order and inversion with two tiny PNGs and 32 reference arrays.
- [Both addresses say 0x16. Where is 55 in the left BIN?](41-bin-alignment.md) · [简体中文](../bin-alignment.zh-CN.md). Move an insertion across a 16-byte row boundary and compare aligned reports with raw file offsets.
- [Why does 4K75 read as 4.8 kΩ with four bands?](42-resistor-bands.md) · [简体中文](../resistor-bands.zh-CN.md). Decode the stripes and compare one reading with both tolerance intervals.
- [Why does a change from 0x25 to 0xA5 show no field changes?](43-svd-fields.md) · [简体中文](../svd-fields.zh-CN.md). Flip unnamed bits and compare two register dumps with a small fictional SVD.
- [Two Syslog errors, three rows after filtering. Why?](44-syslog-filter.md) · [简体中文](../syslog-filter.zh-CN.md). Compare level and text filters on eight records, including a message without a priority prefix.
- [Which 1122 belongs to the CAN payload?](45-slcan-dlc.md) · [简体中文](../slcan-dlc.zh-CN.md). Read the DLC and frame type, then find earlier data when By ID shows RTR.
- [Why does a two-byte overlap change only one byte?](46-firmware-overlay.md) · [简体中文](../firmware-overlay.zh-CN.md). Swap two BIN files, compare shared addresses and check how gaps affect the output CRC32.
- [Same PWM registers, a billion times the period](47-si-units.md) · [简体中文](../si-units.zh-CN.md). Distinguish MHz from mHz, spot a rejected input and see how reusing the displayed frequency changes the error.
- [Two Modbus reads return 1000. Which table did each come from?](48-modbus-tables.md) · [简体中文](../modbus-tables.zh-CN.md). Compare four simulator tables, follow the ninth input bit and reproduce the guide values offline.
- [Why does QCCOM flag two CSV rows when no readings changed?](49-csv-keys.md) · [简体中文](../csv-keys.zh-CN.md). Switch the key column, follow duplicate bus names and check how a +1 mV total can hide a sensor mismatch.
- [Why did the CAN event count rise while both temperatures stayed the same?](50-dbc-mux.md) · [简体中文](../dbc-mux.zh-CN.md). Replay ten multiplexed frames, trace each reading to its timestamp and check how missing samples affect the mean.
- [Why does QCCOM show three rows when the timeout badge says two?](51-log-tags.md) · [简体中文](../log-tags.zh-CN.md). Replay split text and TX records across 60 views, then separate port 2 from port 20.
- [Why does one ADDR= match become four after copying a serial log?](52-log-directions.md) · [简体中文](../log-directions.zh-CN.md). Preserve direction markers, compare whole rows with character selections and check how Echo TX affects imported records.
- [Why does the QCCOM VCD cursor skip 20 ns?](53-vcd-xz.md) · [简体中文](../vcd-xz.zh-CN.md). Distinguish unknown from high impedance, then move a cursor stop by changing one bit.
- [Why do the same 17 bytes have a zero S7 address after splitting?](54-srec-split.md) · [简体中文](../srec-split.zh-CN.md). Read the first S3, compare the S7 entry and check your own S-Record exports.

[QCCOM website](https://www.zenghi.com/en/) · [Public source repository](https://github.com/zenghi/Qccom)
