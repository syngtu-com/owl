<p align="center">
  <img src="assets/owl.png" width="88" height="88" alt="衔着信封的猫头鹰">
</p>

<h1 align="center">Owl</h1>

<p align="center">中文桌面邮件客户端 · macOS Apple Silicon / Windows x64</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases">下载发行版</a> ·
  <a href="docs/user-guide.md">使用手册</a> ·
  <a href="#从源码运行">从源码运行</a> ·
  <a href="LICENSE">使用许可</a>
</p>

Owl 把多个邮箱的来信放进同一个收件箱。你可以按账号筛选，直接用原邮箱回复，也可以把一封邮件变成带截止时间的待办。邮件缓存在本机，断网时仍能阅读已下载的内容、搜索和写草稿。

**收发邮件无需配置模型。** AI 助手和自动化规则默认关闭。需要翻译、摘要或起草回复时，可以接入自己的模型，再指定允许读取的邮箱和邮件内容。

## 开始使用

从 [Releases](https://github.com/syngtu-com/owl/releases) 选择对应平台的安装包。当前源码版本为 **1.0.0**，正式安装包以下载页为准。升级前请阅读[版本与数据兼容说明](docs/distribution.md)。

| 平台 | 安装包 | 启动方式 |
| --- | --- | --- |
| macOS 13 及以上，Apple Silicon | `Owl-v版本-macos-arm64.zip` | 解压后将 `Owl.app` 移到“应用程序” |
| Windows x64 | `Owl-v版本-windows-x64.zip` | 解压整个目录，保留同目录的运行库，打开 `Owl.exe` |

1. 在「设置 → 邮箱管理」中选择「添加邮箱」。可选择 QQ、网易、Gmail、Outlook.com、iCloud、飞书等预设，也可手动填写 IMAP 和 SMTP 服务器。
2. 按服务商要求填写授权码或使用浏览器登录。Gmail 和 Outlook.com 的应用配置见 [OAuth 登录指南](docs/oauth.md)。
3. 点击「启用并同步」。添加第二个账号后，在左下角选择「全部邮箱」，也可以勾选几个账号一起查看。

**从旧版升级**前，请退出应用并备份邮件目录和初始配置目录。正式版和开发版分别保存数据，切勿共用同一数据库。详见[安装与升级](docs/distribution.md)。

## 日常使用

| 场景 | 在 Owl 里可以做什么 |
| --- | --- |
| [整理收件箱](docs/user-guide.md#统一收件箱和发件人) | 按姓名、地址、主题、正文或附件名搜索，用星标、未读和带附件筛选来信。 |
| [写信与回复](docs/user-guide.md#写信与阅读) | 使用富文本或 Markdown，粘贴图片，保留原信引用，发送前预览桌面和手机排版。 |
| [跟进事项](docs/user-guide.md#待办事项与四象限) | 从邮件创建待办，设置负责人、截止时间和提醒，按重要性与紧急性安排顺序。 |
| [双语阅读](docs/ai-results.md) | 在原文、译文和双语对照之间切换，核对段落和表格，必要时只重译一段。 |
| [邮件自动化](docs/user-guide.md#邮件自动化) | 按邮箱启用发票附件归档、会议提醒、垃圾邮件过滤或定时报告，查看执行记录与待审批项。 |
| [复核风险](docs/security-center.md) | 检查可疑链接、远程图片和附件，按单封邮件或来源决定是否加载外部内容。 |

## 数据与权限

- **同步范围**　运行期间每 5 分钟检查一次收件箱和可识别的已发送文件夹，各取最近 50 封。当前不支持实时推送或全量历史同步。草稿保存在本机。
- **服务器写回**　默认只在本机改变已读、星标、归档等状态。需要同步到邮箱服务商时，按账号开启[操作联动](docs/user-guide.md#操作联动)，再选择要写回的操作。
- **本机存储**　授权码、刷新令牌和模型密钥由[加密凭据库](docs/credentials.md)管理。**邮件正文、附件和会话所在的 SQLite 数据库未加密**，请妥善保管[数据目录与备份](docs/user-guide.md#数据目录与备份)。
- **模型访问**　使用外部模型时，获准的邮件内容会发送给所选服务商，调用可能产生费用。可先在[权限管理](docs/ai-permissions.md)中检查读取范围和审批条件，再到「AI 助手 → 用量与限额」设置调用上限。模型起草的回复需由你核对并发送。

## 从源码运行

本仓库包含完整客户端、测试、打包工具和[发行流程](docs/distribution.md#正式发布)。使用 rustup 安装仓库指定的 [Rust 1.100.0](rust-toolchain.toml)，并准备 Python 3.9 及以上版本。macOS 需要 Xcode 命令行工具，Windows 需要 MSVC x64 工具链和 Windows SDK。

在解压或检出的源码根目录执行以下命令。Windows 请使用 MSVC 开发者终端，将 `python3` 换成 `python`。

```sh
rustup component add clippy rustfmt
cargo fetch --locked
python3 scripts/dev.py
```

开发版使用独立的 `Owl Development` 数据目录，默认不加载外部邮件样本。只编译、不启动应用可加上 `--build-only`。

| 命令 | 用途 |
| --- | --- |
| `python3 scripts/check.py` | 检查公开文件范围、依赖和许可清单 |
| `python3 scripts/test.py` | 运行格式、静态检查、Rust 测试和脚本测试 |
| `python3 scripts/build.py` | 在 `target/dist` 生成当前平台的 Owl 安装包与 SHA-256 摘要 |
| `python3 scripts/smoke.py` | 在临时目录验证安装包、首次启动和空邮箱数据库 |

使用 Cargo 时，`cargo run --locked` 在隔离的开发目录运行。`cargo build --release --locked` 编译正式程序，运行它会访问正式邮箱目录。生成可分发的安装包请使用 `python3 scripts/build.py`。

项目采用 Rust 2024、GPUI Kit、Tokio 和 SQLite。桌面入口位于 [src/main.rs](src/main.rs)，业务模块位于 [crates/](crates/)。开发前可查阅[架构说明](docs/architecture.md)、[桌面模块](docs/desktop-modules.md)、[邮件排版](docs/mail-rendering.md)和[交付检查](docs/commercial-release.md)。

如需更新图标，可在 macOS 上运行 `python3 scripts/build_icons.py`，从[图标原图](assets/owl-icon.png)生成各平台资源。

## 许可与贡献

Owl 公开完整客户端源码，使用范围受[许可条款](LICENSE)限制。自 0.8.0 起，Owl 自有部分可按用途选择一份完整许可。

- [PolyForm Noncommercial 1.0.0](licenses/PolyForm-Noncommercial-1.0.0.txt) 允许符合条款的非商业使用、修改和分发。分发时须保留指定通知和许可。
- [PolyForm Internal Use 1.0.0](licenses/PolyForm-Internal-Use-1.0.0.txt) 允许为自身及所在公司的内部经营使用和修改，不授予分发权。

超出所选许可范围的用途请参阅[商业授权说明](COMMERCIAL.md)。历史版本沿用随附条款。[品牌使用](TRADEMARK.md)、[第三方声明](NOTICE)、[第三方许可](THIRD_PARTY_LICENSES.txt)及[对应源码与兼容补丁](THIRD_PARTY_SOURCES.md)分别适用。

提交改动前请阅读[贡献指南](CONTRIBUTING.md)和[贡献许可协议](CLA.md)。报告问题时请使用模拟邮件，移除真实地址、正文和凭据。

**作者** Andersen · © 2026 [四川方寸星图科技有限公司](https://www.syngtu.com)
