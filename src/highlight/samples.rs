//! Short, static snippets for the syntax color preview. Never run as scripts.
use super::Lang;

pub const LANGUAGES: &[Lang] = &[
    Lang::C,
    Lang::Rust,
    Lang::Python,
    Lang::Rhai,
    Lang::Lua,
    Lang::Js,
    Lang::Go,
    Lang::Java,
    Lang::Shell,
    Lang::Asm,
    Lang::Verilog,
    Lang::Vhdl,
    Lang::Dts,
    Lang::Ld,
    Lang::Kconfig,
    Lang::Make,
    Lang::Json,
    Lang::Xml,
    Lang::Ini,
    Lang::Markdown,
];

pub fn example(lang: Lang) -> &'static str {
    match lang {
        Lang::C => {
            r#"#define ADC_MAX 4095U
// 12-bit ADC, 3.3 V reference
static void trace_adc(unsigned raw) {
  printf("%u mV", raw*3300U/ADC_MAX);
}"#
        }
        Lang::Rust => {
            r#"// Decode a sensor register
fn sample(buf: [u8; 2]) {
    let raw = u16::from_be_bytes(buf);
    println!("ADC: {raw}");
}"#
        }
        Lang::Python => {
            r#"# Read a UART response
import serial
with serial.Serial("COM3", 115200,
                   timeout=1) as dev:
    print(dev.readline())"#
        }
        Lang::Rhai => {
            r#"// Check modem signal
sendln("AT+CSQ");
if wait("+CSQ:", 1000) {
    log("Signal received");
}"#
        }
        Lang::Lua => {
            r#"-- Convert a 10-bit sample
local function volts(raw)
    return raw * 3.3 / 1023
end
print("V", volts(512))"#
        }
        Lang::Js => {
            r#"// Format a BLE address byte
function hex(byte) {
    return byte.toString(16)
        .padStart(2, "0");
}"#
        }
        Lang::Go => {
            r#"// Decode a UART status flag
func ready(status uint8) bool {
    const txEmpty = 0x80
    return status & txEmpty != 0
}"#
        }
        Lang::Java => {
            r#"// Sensor status
static String state(int flags) {
    if ((flags & 1) != 0) return "OK";
    return "BUSY";
}"#
        }
        Lang::Shell => {
            r#"# List USB serial ports
for dev in /dev/ttyUSB*; do
    [ -c "$dev" ] && echo "$dev"
done"#
        }
        Lang::Asm => {
            r#"@ Cortex-M status register
read_flag:
    ldr  r0, [r0, #4]
    lsrs r0, r0, #31
    bx   lr"#
        }
        Lang::Verilog => {
            r#"// Active-low LED
module status_led(input wire ready,
                  output wire led_n);
  assign led_n = ready ? 1'b0 : 1'b1;
endmodule"#
        }
        Lang::Vhdl => {
            r#"architecture rtl of status_led is
begin
    led_n <= '0' when ready = '1'
             else '1';
end architecture;"#
        }
        Lang::Dts => {
            r#"/* Debug console */
&uart0 {
    current-speed = <115200>;
    status = "okay";
};"#
        }
        Lang::Ld => {
            r#"/* SRAM bank */
MEMORY {
    RAM (rwx) : ORIGIN = 0x20000000,
                LENGTH = 64K
}"#
        }
        Lang::Kconfig => {
            r#"# Console defaults
config UART_BAUD
    int "Console baud rate"
    range 1200 921600
    default 115200"#
        }
        Lang::Make => "# Build the firmware image\nOBJCOPY = arm-none-eabi-objcopy\napp.bin: app.elf\n\t$(OBJCOPY) -O binary $< $@",
        Lang::Json => {
            r#"{
    "port": "COM3",
    "baud": 115200,
    "rts": false
}"#
        }
        Lang::Xml => {
            r#"<!-- Debug adapter -->
<probe name="SWD">
    <clock unit="kHz">4000</clock>
</probe>"#
        }
        Lang::Ini => {
            r#"; Serial console
[uart]
port = "COM3"
baud = 115200
echo = true"#
        }
        Lang::Markdown => {
            r#"# Sensor board
- Supply: 3.3 V
- Bus: I2C, 400 kHz
> Address: 0x48"#
        }
        Lang::Plain => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::{tokenize, Tok};

    #[test]
    fn previews_are_distinct_compact_and_highlighted() {
        for (i, &lang) in LANGUAGES.iter().enumerate() {
            assert_ne!(lang, Lang::Plain);
            assert!(!LANGUAGES[..i].contains(&lang), "{lang:?}");
            let text = example(lang);
            assert!((3..=5).contains(&text.lines().count()), "{lang:?}");
            assert!(text.lines().all(|line| line.replace('\t', "    ").len() <= 38), "{lang:?}");
            let tokens = tokenize(text, lang);
            assert!(tokens.iter().any(|(_, _, kind)| !matches!(kind, Tok::Text | Tok::Punct)), "{lang:?}");
        }
    }
}
