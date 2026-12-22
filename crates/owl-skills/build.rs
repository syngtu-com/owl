fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/vision.m");
        cc::Build::new()
            .file("src/vision.m")
            .flag("-fobjc-arc")
            .compile("owl_vision");
        for name in ["Foundation", "Vision", "ImageIO", "CoreGraphics"] {
            println!("cargo:rustc-link-lib=framework={name}");
        }
    }
}
