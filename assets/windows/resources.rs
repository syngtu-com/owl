//! Windows 版本信息由当前入口的 Cargo 包决定。GPUI 已提供 DPI 清单。

use std::env;
use std::path::Path;

pub fn compile(assets: &str) {
    let resources = Path::new(assets).join("windows");
    const ENTRY: &str = "assets/windows/app.rc";
    for input in [
        Path::new(ENTRY).to_owned(),
        Path::new(assets).join("Owl.ico"),
        resources.join("owl_version.rc"),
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
    let macros = [
        format!("OWL_VERSION_NUM={}", numbers.join(",")),
        format!("OWL_VERSION_TEXT=\"{}\"", env!("CARGO_PKG_VERSION")),
    ];
    let options = embed_resource::ParamsMacrosAndIncludeDirs(macros, [resources]);
    embed_resource::compile(ENTRY, options)
        .manifest_required()
        .expect("无法嵌入 Owl 图标与版本信息");
}
