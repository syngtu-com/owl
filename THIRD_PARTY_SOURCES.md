# Owl 第三方组件与对应源码

本说明适用于 macOS arm64 和 Windows x64 版本。第三方组件的使用、修改和再分发遵循其各自的原始条款。Owl 的非商业限制和单独商业协议均不覆盖或收窄上游授予的权利。

## 可直接取得的 MPL 源码

Owl 随包提供未经修改的 [option-ext 0.2.0 源码](third-party/option-ext-0.2.0/src/lib.rs)、[实现文件](third-party/option-ext-0.2.0/src/impl.rs)、构建清单、说明及 [MPL-2.0 许可原文](third-party/option-ext-0.2.0/LICENSE.txt)。这些文件可依据 MPL-2.0 使用、修改和再分发。接收者无需账户、付费或联网即可取得。

解压后请打开 `third-party/option-ext-0.2.0/`，macOS 也可在 Owl.app 上选择「显示包内容」，进入 `Contents/Resources/third-party/option-ext-0.2.0/`。原始发布包见 [crates.io](https://crates.io/crates/option-ext/0.2.0)。[cbindgen 0.29.4](https://crates.io/crates/cbindgen/0.29.4) 是 macOS 构建工具，没有随 Owl 分发该工具的可执行程序。

## 系统排版组件

[Wry](https://github.com/tauri-apps/wry) 用于调用 macOS 的 WKWebView 和 Windows 的 WebView2。安装包不附带浏览器引擎。Windows 使用 [webview2-rs](https://github.com/wravery/webview2-rs) 绑定和相应的 WebView2 Loader，目标系统需要可用的 WebView2 Runtime 才能启用该路径。Windows 发布时需核对 [Microsoft WebView2 分发说明](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution) 及所用 SDK 的条款。Rust 依赖和对应许可见 THIRD_PARTY_LICENSES.txt。

## 其他上游材料

- [第三方许可合集](THIRD_PARTY_LICENSES.txt) 按包名和版本列出两个发布目标使用的 Rust 依赖，含构建期工具。方括号编号对应文末去重后的原文。各版本链接可用于查阅源代码。列表包含备选许可，不代表同时选用全部备选条款。
- GPUI Kit 内嵌图标采用 [Lucide ISC 与部分源自 Feather 的 MIT 许可](third-party/LICENSE-LUCIDE)。AI 供应商图标另见 [Lobe Icons 许可](assets/providers/LICENSE)。商标归各自权利人所有，展示图标仅用于识别接口。
- [gpui-fast-macos](vendor/gpui-fast-macos/PATCHES.md) 与 [core-text](vendor/core-text/PATCHES.md) 的来源、修改与许可见 [NOTICE](NOTICE) 和随包的 vendor 文件。Rig 及其工作区组件的 MIT 原文见许可合集。
- 数据库使用 libsqlite3-sys 随附的 SQLite，参见 [SQLite 版权说明](https://www.sqlite.org/copyright.html)。Windows 发行包随附的 Microsoft Visual C++ 运行库受 Microsoft 单独条款约束，见 [再分发说明](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files?view=msvc-170)。本项目未授予额外的运行库再分发权。
