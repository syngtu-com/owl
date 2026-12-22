//! GPUI 窗口、视图及交互适配。服务从应用入口注入。
pub mod layout;
pub mod theme;
mod ui;
#[cfg(test)]
use owl_app::sample;
use owl_app::{ai, mail as protocol, model, store, todo};
pub use ui::{Owl, menus};
