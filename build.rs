fn main() {
    let config = slint_build::CompilerConfiguration::new().embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/app.slint", config).expect("ошибка в интерфейсе");
    println!("cargo:rerun-if-changed=src/icon.ico");
    // значок вшивается в exe; нужен rc.exe из Windows SDK, поэтому только для MSVC
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        winresource::WindowsResource::new().set_icon("src/icon.ico").compile().expect("не удалось вшить значок");
    }
}
