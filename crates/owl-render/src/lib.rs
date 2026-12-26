//! Owl 原生只读文档。仅接收受限排版树或受限 Markdown，不访问网络、文件、存储或模型。
//! @author Andersen
use gpui_kit::{
    assets::IconName as G,
    component::{
        button::{Button, ButtonVariants},
        menu::{ContextMenuExt, PopupMenuItem},
        *,
    },
    prelude::FluentBuilder,
    *,
};
use owl_core::model;
use std::sync::Arc;
pub mod document;
pub mod mail;
pub mod markdown;

/// 由宿主提供当前窗口的颜色快照，渲染器不保存全局主题。
#[derive(Clone, Copy, Default)]
pub struct Colors {
    /// 是否深色
    pub dark: bool,
    /// 前景
    pub text: u32,
    /// 次要文字
    pub sub: u32,
    /// 边框
    pub edge: u32,
    /// 选中
    pub active: u32,
    /// 条带
    pub bar: u32,
    /// 悬停
    pub hover: u32,
    /// 页面
    pub page: u32,
}
/// 渲染内置资源图标。
fn icon(g: G, size: f32) -> Icon {
    Icon::new(g).size(px(size))
}
/// 显示不可交互的短标签。
fn text(value: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .text_color(rgb(color))
        .child(value.into())
}
