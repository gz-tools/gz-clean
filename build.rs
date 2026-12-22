fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint build failed");
    println!("cargo:rerun-if-changed=lang");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set_manifest_file("assets/gz-clean.manifest");
        res.set("ProductName", "GZ Clean");
        res.set("FileDescription", "GZ Clean");
        res.set("LegalCopyright", "MIT License");
        res.compile().expect("Windows resources failed");
    }
}
