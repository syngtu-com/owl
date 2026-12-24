//! 为支持的平台构建本机文字与条码识别桥接。
//! @author Andersen
/// 仅在本机苹果平台构建时连接系统图像识别框架。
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
