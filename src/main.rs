//! Owl 桌面入口。
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
use owl_desktop::{DesktopBuilder, Entitlements, Model, Product};
use std::sync::Arc;

fn main() {
    DesktopBuilder::new(Product::OFFICIAL)
        .register(Model(Arc::new(owl_rig::RigBackend)))
        .register(Entitlements(Arc::new(owl_license::Local)))
        .run();
}
