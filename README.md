<p align="center">
  <img src="assets/owl.png" width="92" height="92" alt="Owl">
</p>

<h1 align="center">Owl · Email Harness</h1>

<p align="center"><strong>让 AI 整理来信、提取待办、起草回复。你决定它能读什么、做什么。</strong><br>中文桌面邮件客户端 · macOS Apple Silicon / Windows x64</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/github/v/release/syngtu-com/owl?style=flat-square&amp;logo=github&amp;labelColor=253447&amp;color=246B60" alt="Release"></a>
  <a href="https://github.com/syngtu-com/owl/releases"><img src="https://img.shields.io/github/downloads/syngtu-com/owl/total?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Downloads"></a>
  <a href="https://github.com/syngtu-com/owl/stargazers"><img src="https://img.shields.io/github/stars/syngtu-com/owl?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Stars"></a>
  <a href="https://github.com/syngtu-com/owl/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/syngtu-com/owl/build.yml?branch=main&amp;label=CI&amp;style=flat-square&amp;logo=githubactions&amp;logoColor=white&amp;labelColor=253447" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-PolyForm-246B60?style=flat-square&amp;labelColor=253447" alt="PolyForm Noncommercial / Internal Use"></a>
</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/badge/Download-246B60?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="下载与历史版本"></a>
  <a href="https://www.syngtu.com"><img src="https://img.shields.io/badge/Website-253447?style=for-the-badge&amp;logo=homepage&amp;logoColor=white" alt="官网"></a>
  <a href="docs/user-guide.md"><img src="https://img.shields.io/badge/Docs-253447?style=for-the-badge&amp;logo=readthedocs&amp;logoColor=white" alt="使用手册"></a>
  <a href="https://github.com/syngtu-com/owl/issues"><img src="https://img.shields.io/badge/Issues-253447?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="反馈问题"></a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/%E2%9C%93%20%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-246B60?style=flat" alt="✓ 简体中文" height="24">
  <a href="docs/readme/en.md"><img src="https://img.shields.io/badge/English-253447?style=flat" alt="English" height="24"></a>
  <a href="docs/readme/zh-Hant.md"><img src="https://img.shields.io/badge/%E7%B9%81%E9%AB%94%E4%B8%AD%E6%96%87-253447?style=flat" alt="繁體中文" height="24"></a>
  <a href="docs/readme/ja.md"><img src="https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-253447?style=flat" alt="日本語" height="24"></a>
  <a href="docs/readme/ko.md"><img src="https://img.shields.io/badge/%ED%95%9C%EA%B5%AD%EC%96%B4-253447?style=flat" alt="한국어" height="24"></a>
</p>

收到「请在周五前确认封面」的邮件？你可以只为工作邮箱开启[自动提取待办](docs/user-guide.md#新邮件处理)。AI 提取任务、负责人和截止时间，你确认后才会收到提醒。处理时，点一下待办旁的信封就能回到原信。

你可以[按邮箱限制模型能读取的内容](docs/ai-permissions.md)，指定哪些操作需要审批，查看每次自动处理的记录。AI 和自动化默认关闭，日常收发无需配置模型。

![Owl 统一收件箱，左侧切换邮箱，中间查看邮件列表，右侧阅读冬季刊封面校样和图片附件](docs/screenshots/inbox.png)

工作邮箱收到一封封面校样，个人邮箱里还有周末的拍摄邀约。Owl 把它们放进同一个收件箱，每封信都标明收件账号。选中校样就能看原信排版和附件，回复时自动选用收到这封信的邮箱。

已下载的邮件可以离线阅读、搜索，草稿保存在本机。

> 图中使用 macOS 开发版和虚构的「山野编辑部」邮件。开发版中的「模拟发送」只用于指定的演示账号，正式版首次启动时邮箱为空。

## 从一封来信到周五交稿

### 用原邮箱回复，发出前看看排版

给编辑部回信时，确认发件账号、补上两处校样意见，再预览桌面和手机上的效果。可以直接用富文本排版，也可以用 Markdown 写长信。需要反复使用的落款和格式，可以存为签名和模板。[查看写信与阅读指南](docs/user-guide.md#写信与阅读)

![写信窗口中以工作邮箱回复编辑部，正文列出封面留白和内页图注两项修改意见](docs/screenshots/compose.png)

### 把承诺的截止时间留在原信旁

「周五前确认图注」可以直接从邮件创建为待办。填上负责人和截止时间，按重要性、紧急性排进四象限。开始处理时，点击任务旁的信封就能回到原信，找回附件和上下文。[查看待办与四象限指南](docs/user-guide.md#待办事项与四象限)

![四象限看板将封面确认、印刷数量、摄影选片等八项模拟待办分组，每项均可回到关联邮件](docs/screenshots/tasks.png)

## 还可以这样处理邮件

| 想做的事 | 在 Owl 中操作 |
| --- | --- |
| [找回一份附件](docs/user-guide.md#统一收件箱和发件人) | 选中一个或多个邮箱，按发件人、主题、正文或附件名搜索，再用星标、未读或带附件筛选。 |
| [对照阅读外文邮件](docs/ai-results.md) | 接入自己的模型后，在原文、译文和双语对照之间切换。遇到表格或术语，可以只重译一段。 |
| [减少重复操作](docs/user-guide.md#邮件自动化) | 为指定邮箱开启发票附件归档、会议提醒、垃圾邮件过滤或定时报告，随时查看执行记录和待审批项。 |
| [检查陌生来信](docs/security-center.md) | 核对链接、远程图片和附件的风险，按单封邮件或来源决定是否加载外部内容。 |

## 开始使用

请在 [GitHub Releases](https://github.com/syngtu-com/owl/releases) 选择安装包，核对同名 `.sha256` 或 `SHA256SUMS.txt`。旧版本可能只提供 ZIP。若尚无合适的版本，可以[从源码运行](#从源码运行)。

| 平台 | 推荐安装方式 | ZIP 便携包 |
| --- | --- | --- |
| macOS 13 及以上，Apple Silicon | 打开 `Owl-v版本-macos-arm64.dmg`，将 Owl 拖入“应用程序” | 解压 `Owl-v版本-macos-arm64.zip` 后移动 Owl.app |
| Windows x64 | 运行 `Owl-v版本-windows-x64-setup.exe`，按向导安装 | 完整解压 `Owl-v版本-windows-x64.zip` 后打开 Owl.exe，保留同目录运行库 |

**Windows 安装与升级**　先保存工作并备份数据。手动安装时，若提示 Owl 正在运行，确认后安装器会请求正常退出并等待。若未能退出，请检查写信窗口和后台任务，从托盘选择「退出 Owl」，再重试。安装器不会强制结束进程。安装后从开始菜单启动，不要同时运行旧便携版。

**邮箱网络**　在「设置 → 代理设置」选择系统代理、HTTP CONNECT 或 SOCKS5，勾选要使用代理的邮箱。使用 VPN 时由系统控制路由。详见[邮箱代理与登录](docs/user-guide.md#邮箱代理与登录)。

**通知与后台运行**　新到未读邮件、待办到期、未读数字和关闭窗口后继续运行默认开启。可在「设置 → 通知管理」逐项关闭，升级保留已保存的选择。关闭主窗口后可从托盘或菜单栏重新打开。横幅、声音和锁屏显示请在系统设置中调整。邮件通知只显示本轮新增数量，待办通知不显示标题。关闭系统通知不影响应用内到期提示。退出 Owl 后不再同步或检查到期事项。

**应用内升级**　正式版启动后会自动检查稳定版，此后每 12 小时检查一次。点击「有新版本」或进入「设置 → 关于 Owl」，下载并校验后再确认安装。可关闭自动检查。Windows 便携版会打开安装向导。[查看升级与备份说明](docs/distribution.md#应用内升级)

**外观**　右上角的调色板可切换晨雾白、夜枭黑、曜夜紫、深海蓝、琥珀棕或跟随系统。也可以在「设置 → 外观」自定义强调色、侧栏、邮件列表和阅读区的颜色。预览后点「保存并使用」，重启后保留选择。

### 添加邮箱

1. 在「设置 → 邮箱管理」中选择「添加邮箱」。输入地址识别服务商，或选择 QQ、网易、Gmail、Outlook.com、Microsoft 365、iCloud、飞书等预设。企业邮箱可主动按域名查找配置，也可手动填写服务器。
2. 按服务商提示填写授权码或登录。Google 浏览器授权需自备桌面应用配置。Owl 正式版已预置 Microsoft 登录，个人邮箱选「Outlook / Hotmail」，工作或学校邮箱选「Microsoft 365」，在浏览器确认授权即可。也可使用设备代码或自有应用，详见 [OAuth 登录指南](docs/oauth.md)。
3. 点击「添加邮箱」，收件验证通过后可在后台同步期间继续添加。添加第二个账号后，在左下角选择「全部邮箱」，也可以勾选几个账号一起查看。

**macOS 下载提示**　当前打包流程未使用 Apple Developer ID 签名与公证，其他 Mac 可能阻止首次打开。请核实来源并阅读[安装与升级说明](docs/distribution.md#安装与升级)。替换已有安装前请先退出应用并备份数据。

## 数据与权限

- **同步范围**　运行期间每 5 分钟检查一次收件箱和可识别的已发送文件夹，各取最近 50 封。当前不支持实时推送或全量历史同步。草稿保存在本机。
- **服务器写回**　默认只在本机改变已读、星标、归档等状态。需要同步到邮箱服务商时，按账号开启[操作联动](docs/user-guide.md#操作联动)，再选择要写回的操作。
- **本机存储**　授权码、刷新令牌和模型密钥由[加密凭据库](docs/credentials.md)管理。**邮件正文、附件和会话所在的 SQLite 数据库未加密**，请妥善保管[数据目录与备份](docs/user-guide.md#数据目录与备份)。
- **模型访问**　使用外部模型时，获准的邮件内容会发送给所选服务商，调用可能产生费用。可先在[权限管理](docs/ai-permissions.md)中检查读取范围和审批条件，再到「AI 助手 → 用量与限额」设置调用上限。模型起草的回复需由你核对并发送。

## 从源码运行

本仓库包含完整客户端、测试、打包工具和[发行流程](docs/distribution.md#正式发布)。使用 rustup 安装仓库指定的 [Rust 1.100.0](rust-toolchain.toml)，并准备 Python 3.9 及以上版本。macOS 需要 Xcode 命令行工具，制作 DMG 前需[安装镜像布局工具](docs/distribution.md#macos-镜像构建)，Windows 需要 MSVC x64 工具链和 Windows SDK。制作 Windows 安装器还需 Inno Setup 6.3 或更高的 6.x 版本。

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
| `python3 scripts/build.py` | 在 `target/dist` 生成当前平台的原生安装包、ZIP 和独立 SHA-256 摘要 |
| `python3 scripts/smoke.py` | 在临时目录验证安装包、首次启动和空邮箱数据库 |

使用 Cargo 时，`cargo run --locked` 在隔离的开发目录运行。`cargo build --release --locked` 编译正式程序，运行它会访问正式邮箱目录。生成可分发的安装包请使用 `python3 scripts/build.py`。

项目采用 Rust 2024、GPUI Kit、Tokio 和 SQLite。桌面入口位于 [src/main.rs](src/main.rs)，业务模块位于 [crates/](crates/)。开发前可查阅[架构说明](docs/architecture.md)、[桌面模块](docs/desktop-modules.md)、[邮件排版](docs/mail-rendering.md)和[交付检查](docs/commercial-release.md)。

如需更新图标，可在 macOS 上运行 `python3 scripts/build_icons.py`，从[图标原图](assets/owl-icon.png)生成各平台资源。

## 许可与贡献

Owl 公开完整客户端源码，使用范围受[许可条款](LICENSE)限制。对于四川方寸星图科技有限公司有权许可的 Owl 自有部分，请根据用途选择以下一份完整许可。

- [PolyForm Noncommercial 1.0.0](licenses/PolyForm-Noncommercial-1.0.0.txt) 允许符合条款的非商业使用、修改和分发。分发时须保留指定通知和许可。
- [PolyForm Internal Use 1.0.0](licenses/PolyForm-Internal-Use-1.0.0.txt) 允许为自身及所在公司的内部经营使用和修改，不授予分发权。

超出所选许可范围的用途请参阅[商业授权说明](COMMERCIAL.md)。[品牌使用](TRADEMARK.md)、[第三方声明](NOTICE)、[第三方许可](THIRD_PARTY_LICENSES.txt)及[对应源码与兼容补丁](THIRD_PARTY_SOURCES.md)分别适用。

提交改动前请阅读[贡献指南](CONTRIBUTING.md)和[贡献许可协议](CLA.md)。报告问题时请使用模拟邮件，移除真实地址、正文和凭据。

**软件作者** 方寸星图 · © 2026 [四川方寸星图科技有限公司](https://www.syngtu.com)
