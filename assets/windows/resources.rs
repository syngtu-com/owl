//! Windows 版本信息由当前入口的 Cargo 包决定。由最终程序嵌入 Tauri 对话框和缩放所需清单。
//! @author Andersen

use std::env;
use std::path::Path;

/// 按构建身份写入应用名和版本，跟踪资源变动以触发重新编译。
pub fn compile(assets: &str) {
    let resources = Path::new(assets).join("windows");
    /// 资源编译器的唯一入口，路径相对 Cargo 包根目录。
    const ENTRY: &str = "assets/windows/app.rc";
    for input in [
        Path::new(ENTRY).to_owned(),
        Path::new(assets).join("Owl.ico"),
        resources.join("owl_version.rc"),
        resources.join("app.manifest"),
    ] {
        println!("cargo:rerun-if-changed={}", input.display());
    }
    if env::var_os("CARGO_CFG_TARGET_OS").as_deref() != Some("windows".as_ref()) {
        return;
    }
    let numbers = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
        "0",
    ];
    let identity = if cfg!(debug_assertions) {
        "OWL_DEVELOPMENT=1"
    } else {
        "OWL_OFFICIAL=1"
    };
    let macros = [
        identity.to_owned(),
        format!("OWL_VERSION_NUM={}", numbers.join(",")),
        format!("OWL_VERSION_TEXT=\"{}\"", env!("CARGO_PKG_VERSION")),
    ];
    let options = embed_resource::ParamsMacrosAndIncludeDirs(macros, [resources]);
    embed_resource::compile(ENTRY, options)
        .manifest_required()
        .expect("无法嵌入 Owl 图标与版本信息");
}
