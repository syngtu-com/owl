//! Owl 桌面入口。调试构建与正式构建隔离数据和凭据。
//! @author Andersen
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(debug_assertions)]
mod offline;

use owl_desktop::{Capabilities, DesktopBuilder, Local, Model, Product};
use std::sync::Arc;

/// 开发版与正式版注册相同的模型后端和本地能力。
fn desktop() -> DesktopBuilder {
    DesktopBuilder::new(Product::CURRENT)
        .register(Model(Arc::new(owl_rig::RigBackend)))
        .register(Capabilities(Arc::new(Local)))
}

/// 供跨平台打包器直接核对目标与版本，无需启动 GUI 或打开数据库。
const BUILD: &str = if cfg!(debug_assertions) {
    concat!("owl-build/development/", env!("CARGO_PKG_VERSION"), "/end")
} else {
    concat!("owl-build/official/", env!("CARGO_PKG_VERSION"), "/end")
};

/// 查询构建信息时直接返回，避免打包检查触发凭据初始化。
fn main() {
    owl_desktop::sandbox::enter();
    // 发行包只以固定内存输入验证真实隔离能力，不读取邮箱目录或用户指定的文件。
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--check-isolation")
    {
        if owl_desktop::sandbox::check(include_bytes!("../assets/owl.png")).is_err() {
            std::process::exit(72);
        }
        return;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--build-info")
    {
        println!("{BUILD}");
        return;
    }
    #[cfg(debug_assertions)]
    offline::register();
    desktop().run();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 校验历史应用标识、数据目录和覆盖变量的对应关系。
    #[test]
    fn identities_preserve_the_original_vault_and_storage_domains() {
        for (p, id, home, var) in [
            (Product::OFFICIAL, "com.owl.desktop", "Owl", "OWL_DATA_DIR"),
            (
                Product::DEVELOPMENT,
                "com.owl.desktop.development",
                "Owl Development",
                "OWL_DEVELOPMENT_DATA_DIR",
            ),
        ] {
            assert_eq!(
                (p.identifier, p.data_directory, p.data_env),
                (id, home, var)
            );
            assert_eq!(p.version, env!("CARGO_PKG_VERSION"));
        }
        let (expected, marker) = if cfg!(debug_assertions) {
            ("com.owl.desktop.development", "development")
        } else {
            ("com.owl.desktop", "official")
        };
        assert_eq!(Product::CURRENT.identifier, expected);
        assert_eq!(
            BUILD,
            format!("owl-build/{marker}/{}/end", Product::CURRENT.version)
        );
    }

    /// 验证模型先于能力策略加载，保留已有模块标识。
    #[test]
    fn all_builds_register_the_same_local_modules() {
        let app = desktop().build().unwrap();
        assert_eq!(
            app.module_ids().collect::<Vec<_>>(),
            ["owl.model", "owl.entitlements"]
        );
    }
}
