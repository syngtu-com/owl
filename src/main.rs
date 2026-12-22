//! Owl 桌面入口。
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
use std::sync::Arc;

fn main() {
    owl_desktop::run(
        owl_desktop::Product::OFFICIAL,
        Arc::new(owl_rig::RigBackend),
        Arc::new(owl_license::Local),
    );
}
