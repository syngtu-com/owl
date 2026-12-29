//! 生成本地前端资源清单和当前构建的原生语言表。
//! @author Andersen
/// 独立执行 Cargo 时也校验同一套资源。生成物仅落在 OUT_DIR。
fn main() {
    let generator = "../../scripts/locales.mjs";
    println!("cargo:rerun-if-changed={generator}");
    println!("cargo:rerun-if-changed=../../locales");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("locale.rs");
    let result = std::process::Command::new("node")
        .args([generator, "--rust"])
        .arg(output)
        .status()
        .expect("生成语言资源需要 Node.js");
    assert!(result.success(), "语言资源校验失败");
    tauri_build::build();
}
