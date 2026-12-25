//! 账号、邮件、文件夹，不依赖界面、网络或存储实现。
//! @author Andersen
pub mod link;
pub mod model;
pub mod network;
pub mod providers;
pub mod safety;
#[cfg(any(test, feature = "test-fixtures"))]
pub mod sample;
