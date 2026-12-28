# Owl 第三方组件与对应源码

本说明适用于 macOS arm64 和 Windows x64 版本。第三方组件的使用、修改和再分发遵循其各自的原始条款。Owl 的两种公开许可和单独商业协议均不覆盖或收窄上游授予的权利。

## 可直接取得的 MPL 源码

Owl 随包提供未经修改的 [option-ext 0.2.0 源码](third-party/option-ext-0.2.0/src/lib.rs)、[实现文件](third-party/option-ext-0.2.0/src/impl.rs)、构建清单、说明及 [MPL-2.0 许可原文](third-party/option-ext-0.2.0/LICENSE.txt)。这些文件可依据 MPL-2.0 使用、修改和再分发。接收者无需账户、付费或联网即可取得。

解压后请打开 `third-party/option-ext-0.2.0/`，macOS 也可在 Owl.app 上选择「显示包内容」，进入 `Contents/Resources/third-party/option-ext-0.2.0/`。原始发布包见 [crates.io](https://crates.io/crates/option-ext/0.2.0)。[cbindgen 0.28.0](https://crates.io/crates/cbindgen/0.28.0) 是 macOS 构建工具，没有随 Owl 分发该工具的可执行程序。

Tauri 构建中的下列 MPL 组件使用未经修改的上游发布包。可直接下载 [selectors 0.41.0](https://crates.io/api/v1/crates/selectors/0.41.0/download)、[cssparser 0.38.0](https://crates.io/api/v1/crates/cssparser/0.38.0/download)、[cssparser-macros 0.7.1](https://crates.io/api/v1/crates/cssparser-macros/0.7.1/download) 和 [dtoa-short 0.3.5](https://crates.io/api/v1/crates/dtoa-short/0.3.5/download) 源码。版本与校验值见 Cargo.lock。

## 桌面界面依赖

Vue 界面的运行依赖由 frontend/package-lock.json 锁定，声明随 THIRD_PARTY_LICENSES.txt 提供。WebView2 绑定与 alloc-stdlib 的许可分别取自 [webview2-rs](https://github.com/wravery/webview2-rs/tree/edc2caf886175ccaebe86078c9cfe1ae2a187328) 和 [rust-alloc-no-stdlib](https://github.com/dropbox/rust-alloc-no-stdlib/tree/0a81fd6928ea3b33c8cd484aa4575d50ffb98012) 上游仓库。

## 邮件协议兼容补丁

[imap 2.4.1](vendor/imap/PATCHES.md) 使用仓库内的响应解析与监听结束修正。保留上游 [MIT](vendor/imap/LICENSE-MIT) 和 [Apache-2.0](vendor/imap/LICENSE-APACHE) 许可。

## macOS 兼容补丁

- [core-text 21.0.0](vendor/core-text/PATCHES.md) 对 macOS 13.0 返回的特定字体属性值做兼容处理。保留 [原始署名](vendor/core-text/COPYRIGHT)、[MIT](vendor/core-text/LICENSE-MIT) 和 [Apache-2.0](vendor/core-text/LICENSE-APACHE) 许可。
- [gpui_platform_macos 0.3.0](vendor/gpui_platform_macos/PATCHES.md) 包含稳定版 Rust 编译兼容和应用图标刷新补丁。上游署名及 [Apache-2.0 许可](vendor/gpui_platform_macos/LICENSE-APACHE) 随包保留。

## 系统凭据访问

macOS 凭据模块直接使用 [security-framework 3.7.0](https://crates.io/crates/security-framework/3.7.0) 访问系统钥匙串。许可为 MIT 或 Apache-2.0，原文见 THIRD_PARTY_LICENSES.txt。

## 其他上游材料

- [第三方许可合集](THIRD_PARTY_LICENSES.txt) 按包名和版本列出两个发布目标使用的 Rust 依赖，含构建期工具。方括号编号对应文末去重后的原文。各版本链接可用于查阅源代码。列表包含备选许可，不代表同时选用全部备选条款。
- GPUI Kit 内嵌图标采用 [Lucide ISC 与部分源自 Feather 的 MIT 许可](third-party/LICENSE-LUCIDE)。AI 供应商图标另见 [Lobe Icons 许可](assets/providers/LICENSE)。商标归各自权利人所有，展示图标仅用于识别接口。
- 构建工具及采用 Apache-2.0 的组件可查阅 [Apache 2.0 许可原文](third-party/LICENSE-APACHE-2.0)。
- Rig 及其工作区组件的 MIT 原文见[许可合集](THIRD_PARTY_LICENSES.txt)。上游作者和本地修改声明见 [NOTICE](NOTICE)。
- 数据库使用 libsqlite3-sys 随附的 SQLite，参见 [SQLite 版权说明](https://www.sqlite.org/copyright.html)。Windows 发行包随附的 Microsoft Visual C++ 运行库受 Microsoft 单独条款约束，见 [再分发说明](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files?view=msvc-170)。本项目未授予额外的运行库再分发权。
