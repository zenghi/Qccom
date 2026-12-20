// Windows: embed the icon and version info into the exe (shown by Explorer and the taskbar)
fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo build output directory"));
    for (source, packed) in [
        ("assets/i18n.tsv", "i18n.deflate"),
        ("docs/USER_GUIDE.md", "manual-en.deflate"),
        ("docs/USER_GUIDE.zh-CN.md", "manual-zh.deflate"),
    ] {
        println!("cargo:rerun-if-changed={source}");
        let bytes = std::fs::read(source).unwrap_or_else(|err| panic!("read {source}: {err}"));
        let compressed = miniz_oxide::deflate::compress_to_vec(&bytes, 9);
        std::fs::write(out.join(packed), compressed).unwrap_or_else(|err| panic!("write {packed}: {err}"));
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico")
            .set("ProductName", "QCCOM")
            .set("FileDescription", "QCCOM - Serial / TCP / UDP / MQTT debug tool")
            .set("OriginalFilename", "qccom.exe");
        if let Err(e) = res.compile() {
            println!("cargo:warning=failed to embed the Windows icon: {e}");
        }
    }
}
