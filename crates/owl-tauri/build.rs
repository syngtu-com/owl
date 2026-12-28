//! 生成本地前端资源清单。
//! @author Andersen
/// 使用工作区版本，Windows 图标仍由客户端入口编译。
fn main() {
    tauri_build::build();
}
