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
            r#"#define CH 0  // ADC input
void report(Device dev, int limit) {
  int value = dev.read(CH);
  dev.ready = value > limit;
  if (dev.ready) printf("%d", value);
}"#
        }
        Lang::Rust => {
            r#"// Track out-of-range samples
fn report(dev: &Device, limit: u16) {
    let raw = dev.read(0);
    if raw > limit { log(dev.id); }
    println!("ADC: {raw}");
}"#
        }
        Lang::Python => {
            r#"# Read a UART response
def report(port, size=16):
    data = port.read(size)
    if data:
        print(port.name, data.hex())"#
        }
        Lang::Rhai => {
            r#"// Check modem signal
fn probe(timeout) {
    sendln("AT+CSQ");
    let ok = wait("+CSQ:", timeout);
    if ok { log("Signal received"); }
}
probe(1000);"#
        }
        Lang::Lua => {
            r#"-- Convert a 10-bit ADC sample
local function volts(dev, pin)
    local raw = dev:read(pin)
    print("ADC", dev.id, raw)
    return raw * 3.3 / 1023
end"#
        }
        Lang::Js => {
            r#"// Decode a BLE notification
function report(dev, packet) {
  const raw = packet.getUint16(0);
  dev.value = raw / 100;
  log("ADC", dev.value);
}"#
        }
        Lang::Go => {
            r#"// Check sensor state
func report(d Device, limit int) {
    value := d.Read(0)
    if value > limit {
        println("Alert", d.ID)
    }
}"#
        }
        Lang::Java => {
            r#"// Sensor status
void report(Device dev, int limit) {
    int value = dev.read(0);
    log("ADC", dev.id, value);
    dev.ready = value > limit;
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
            assert!((3..=7).contains(&text.lines().count()), "{lang:?}");
            assert!(text.lines().all(|line| line.replace('\t', "    ").len() <= 38), "{lang:?}");
            let tokens = tokenize(text, lang);
            assert!(tokens.iter().any(|(_, _, kind)| !matches!(kind, Tok::Text | Tok::Punct)), "{lang:?}");
        }
    }

    #[test]
    fn default_preview_distinguishes_variables_parameters_calls_and_members() {
        use crate::highlight::{pal::Role, role};
        let source = example(Lang::C);
        let tokens = tokenize(source, Lang::C);
        for (word, expected) in [
            ("value", Role::VARIABLE),
            ("limit", Role::PARAM),
            ("report", Role::DEFINITION),
            ("printf", Role::FUNC),
            ("read", Role::METHOD),
            ("ready", Role::FIELD),
        ] {
            assert!(
                tokens.iter().any(|&(start, end, t)| &source[start..end] == word && role(t) == expected),
                "{word} was not marked as {}",
                expected.label()
            );
        }
    }
}
