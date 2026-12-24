//! 桌面客户端构建时按目标平台准备应用资源。
//! @author Andersen
#[path = "assets/windows/resources.rs"]
mod resources;

/// 将当前应用身份和版本交给平台资源编译入口。
fn main() {
    resources::compile("assets");
}
