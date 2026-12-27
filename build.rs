fn main() {
    println!("cargo:rerun-if-changed=src/icon.ico");
    // значок вшивается в exe; нужен rc.exe из Windows SDK, поэтому только для MSVC
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        winresource::WindowsResource::new().set_icon("src/icon.ico").compile().expect("не удалось вшить значок");
    }
}
