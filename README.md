<p align="center">
  <img src="assets/owl.png" width="92" height="92" alt="Owl">
</p>

<h1 align="center">Owl · Email Harness</h1>

<p align="center"><strong>中英文界面随时切换，多邮箱来信一起管理。</strong><br>简体中文 / English · 本地优先的桌面邮件客户端 · macOS Apple Silicon / Windows x64</p>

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

<p align="center">项目介绍<br>
  <img src="https://img.shields.io/badge/%E2%9C%93%20%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-246B60?style=flat" alt="✓ 简体中文" height="24">
  <a href="docs/readme/en.md"><img src="https://img.shields.io/badge/English-253447?style=flat" alt="English" height="24"></a>
  <a href="docs/readme/zh-Hant.md"><img src="https://img.shields.io/badge/%E7%B9%81%E9%AB%94%E4%B8%AD%E6%96%87-253447?style=flat" alt="繁體中文" height="24"></a>
  <a href="docs/readme/ja.md"><img src="https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-253447?style=flat" alt="日本語" height="24"></a>
  <a href="docs/readme/ko.md"><img src="https://img.shields.io/badge/%ED%95%9C%EA%B5%AD%EC%96%B4-253447?style=flat" alt="한국어" height="24"></a>
</p>

## 一封来信，跟进到交稿

「请在周五 16:00 前确认封面。」打开这封信，你可以对照原稿核实署名，把交稿时间记成待办，再从工作邮箱回复。到了周末，周报还会列出这次决定依据的邮件。

**Owl 把工作和个人邮箱放进同一个收件箱。** 邮件和草稿保存在本机，日常收发、搜索和管理待办无需配置模型。需要时，接入自己的 AI 模型来翻译邮件、提取待办或起草回复。你决定它能读哪些邮件、哪些操作需要批准。

![夜枭黑主题的统一收件箱，右侧展示冬季刊的排版、处理记录和 PDF 附件](docs/screenshots/v2/inbox.png)

> 本页展示 **v2.0.0** 的夜枭黑主题。截图使用本地运行的前端和虚构的邮件、账号、模型回答及处理记录。下载安装请以 [正式发布页](https://github.com/syngtu-com/owl/releases/latest) 标注的版本为准。使用 v1 的读者可查阅 [v1.0.6 手册](https://github.com/syngtu-com/owl/blob/v1.0.6/docs/user-guide.md) 和 [v1 分支](https://github.com/syngtu-com/owl/tree/v1)。

[开始使用](#开始使用) · [中英文界面](#用熟悉的界面读不同语言的邮件) · [多邮箱](#添加邮箱) · [数据与权限](#数据与权限) · [图文手册](docs/user-guide.md) · [架构图](docs/architecture.md#运行时架构) · [从源码运行](#从源码运行)

### 用熟悉的界面，读不同语言的邮件

在「设置 → 外观 → 界面语言」选择 **简体中文** 或 **English**。主窗口、独立助手和托盘菜单一起切换。设置指南支持用中文或英文离线搜索。

比如，你可以保留中文界面，把英文来信[按段落对照阅读](docs/ai-results.md)，再用英文起草回复。手动翻译时可单独选择目标语言。切换界面语言不会改写原信、草稿或历史译文，也不会触发新的模型调用。

### 先看哪封信，再决定要做什么

工作和个人邮箱可以一起看，也可以只勾选相关账号。列表会标明每封信属于哪个邮箱。找文件时，按附件名搜索已下载的邮件。清理积压时，切换到[未读优先或四象限优先级](docs/user-guide.md#邮件排序)。

**邮件四象限**帮你决定先读哪封。封面校样和首批印数排在「重要且紧急」，下个季度的签售安排可以留到稍后。右键调整象限，点击信件旁的「＋」就能创建待办。

![邮件四象限里，封面校样、签售安排、场地通知和摄影参考分属四个象限](docs/screenshots/v2/matrix.png)

**待办四象限**跟踪具体行动。给「确认封面留白和摄影署名」填上负责人和截止时间，按「今天」筛选。需要重新核对那 8 毫米的留白时，点信封就能回到原信。[了解提醒和待确认事项](docs/user-guide.md#待办事项与四象限)

![待办看板，每项显示负责人、时间和来源邮件，右侧可以返回原信](docs/screenshots/v2/tasks.png)

### 对照原信问 AI，自己决定如何回复

打开侧栏，先看「关联邮件」里有哪几封信。可以只问编辑部这封信，也可以加上摄影师的选片清单一起问。核对回答后，点击「放入回复草稿」继续修改。阅读外文邮件时，还可以[对照译文、重译单段](docs/ai-results.md)。

![AI 助手根据一封关联邮件列出截止时间、两项要求和建议回复](docs/screenshots/v2/assistant.png)

回复会选用收信账号。用富文本标出修改意见，或切换到 Markdown 写长信。附上批注稿、插入签名，预览后再发送。没写完的草稿保存在本机。[写信与阅读指南](docs/user-guide.md#写信与阅读)

![工作邮箱的回信草稿，包含两条修改意见、签名和标注后的校样附件](docs/screenshots/v2/compose.png)

### Email Harness · 给重复工作设定规则

你可以只为工作邮箱开启「自动提取待办」，让会议邀请生成提醒，同时让两个邮箱都在本机归档发票。每条规则单独选择邮箱。自动提取的待办先进入「待确认」，核对后才会提醒。自动起草的回信也需要你发送。

![邮件自动化设置，自动提取待办仅用于工作邮箱，发票归档用于全部邮箱](docs/screenshots/v2/automation.png)

| 想控制什么 | 去哪里看 |
| --- | --- |
| 模型能读哪些内容、何时必须询问 | [权限管理](docs/ai-permissions.md) 设置读取范围、操作权限和审批条件 |
| 哪些规则在收件时执行 | [邮件自动化](docs/user-guide.md#新邮件处理) 区分本机处理和模型调用，逐条选择邮箱 |
| 为什么一封信没有生成待办 | 展开信件的处理记录，或在[活动记录](docs/user-guide.md#查看活动记录)按任务、权限和模型调用排查 |

### 周报里的结论可以回到原信核实

在「智能报告」手动生成日报、周报，或[安排定时报告](docs/user-guide.md#定时报告)。看到「首批印数待确认」，点报告底部对应的「查看原信」，就能核对印务中心的要求。

![冬季刊周报，进展和下周安排下方列出四封可回看的来源邮件](docs/screenshots/v2/reports.png)

### 陌生来信，先看风险再决定是否放行

「安全防护」负责风险检测和垃圾邮件过滤，通过防护的来信才进入整理规则。「安全中心」列出触发原因。遇到可疑附件，可以先标记「我知道了」，继续保留限制。解除限制需要单独操作。

![安全中心列出双重扩展名附件和链接目标不一致两种风险，区分知晓与解除限制](docs/screenshots/v2/security.png)

Owl 用独立受限进程处理收件解析和阅读图片，正文在隔离区显示。加载外部图片可能向来源站点暴露 IP 和阅读时间，请按需授权。[了解沙箱范围与内容授权](docs/security-center.md)

<details>
<summary><strong>按自己的习惯调整配色、列表密度与头像</strong></summary>

在「设置 → 外观」选择五套内置配色之一、跟随系统，或单独调整强调色、侧栏、列表和阅读区。原始邮件和写信内容保留各自的颜色。

![外观设置展示五套内置配色、跟随系统、自定义配色入口及三档列表密度](docs/screenshots/v2/appearance.png)

</details>

## 开始使用

请在 [GitHub Releases](https://github.com/syngtu-com/owl/releases) 选择安装包，核对同名 `.sha256` 或 `SHA256SUMS.txt`。旧版本可能只提供 ZIP。若尚无合适的版本，可以[从源码运行](#从源码运行)。

| 平台 | 推荐安装方式 | ZIP 便携包 |
| --- | --- | --- |
| macOS 13 及以上，Apple Silicon | 打开 `Owl-v版本-macos-arm64.dmg`，将 Owl 拖入“应用程序” | 解压 `Owl-v版本-macos-arm64.zip` 后移动 Owl.app |
| Windows x64（需 WebView2 Runtime） | 运行 `Owl-v版本-windows-x64-setup.exe`，按向导安装 | 完整解压 `Owl-v版本-windows-x64.zip` 后打开 Owl.exe，保留同目录运行库 |

**Windows 安装与升级**　先保存工作并备份数据。手动安装时，若提示 Owl 正在运行，确认后安装器会请求正常退出并等待。若未能退出，请检查写信窗口和后台任务，从托盘选择「退出 Owl」，再重试。安装器不会强制结束进程。安装后从开始菜单启动，不要同时运行旧便携版。

**邮箱网络**　在「设置 → 代理设置」选择系统代理、HTTP CONNECT 或 SOCKS5，勾选要使用代理的邮箱。使用 VPN 时由系统控制路由。详见[邮箱代理与登录](docs/user-guide.md#邮箱代理与登录)。

**通知与后台运行**　新到未读邮件、待办到期、未读数字和关闭窗口后继续运行默认开启。可在「设置 → 通知管理」逐项关闭，升级保留已保存的选择。关闭主窗口后可从托盘或菜单栏重新打开。横幅、声音和锁屏显示请在系统设置中调整。邮件通知只显示本轮新增数量，待办通知不显示标题。关闭系统通知不影响应用内到期提示。退出 Owl 后不再同步或检查到期事项。

**应用内升级**　正式版启动后会自动检查稳定版，此后每 12 小时检查一次。点击「有新版本」或进入「设置 → 关于 Owl」，下载并校验后再确认安装。可关闭自动检查。Windows 便携版会打开安装向导。[查看升级与备份说明](docs/distribution.md#应用内升级)

**从 v1 升级**　先保存草稿，完全退出旧版并[备份数据目录](docs/user-guide.md#数据目录与备份)。请勿让两个版本同时使用同一目录。升级后核对邮箱、草稿、签名和权限设置。开发版使用独立数据目录。

### 添加邮箱

1. 在「设置 → 邮箱管理」中选择「添加邮箱」。输入地址识别服务商，或选择 QQ、网易、Gmail、Outlook.com、Microsoft 365、iCloud、飞书等预设。企业邮箱可主动按域名查找配置，也可手动填写服务器。
2. 按服务商提示填写授权码或登录。Google 浏览器授权需自备桌面应用配置。Owl 正式版已预置 Microsoft 登录，个人邮箱选「Outlook / Hotmail」，工作或学校邮箱选「Microsoft 365」，在浏览器确认授权即可。也可使用设备代码或自有应用，详见 [OAuth 登录指南](docs/oauth.md)。
3. 点击「添加邮箱」，收件验证通过后可在后台同步期间继续添加。添加第二个账号后，在左下角选择「全部邮箱」，也可以勾选几个账号一起查看。

**macOS 下载提示**　当前打包流程未使用 Apple Developer ID 签名与公证，其他 Mac 可能阻止首次打开。请核实来源并阅读[安装与升级说明](docs/distribution.md#安装与升级)。替换已有安装前请先退出应用并备份数据。

## 数据与权限

- **同步范围**　[智能同步](docs/user-guide.md#收信与同步)优先实时监听收件箱。完整检查还会读取能识别的垃圾邮件和已发送文件夹，各目录检查最近 50 封。可按邮箱开启归档、已删除和最多 8 个自定义文件夹的只读同步。草稿保存在本机。
- **垃圾邮件**　Outlook 等服务商直接拦截的来信会出现在「垃圾箱」。打开后仍保留未读状态。到「邮箱管理 → 同步详情 → 服务器文件夹」可以核对下载和跳过的数量。
- **服务器写回**　默认只在本机改变已读、星标、归档等状态。需要同步到邮箱服务商时，按账号开启[操作联动](docs/user-guide.md#操作联动)，再选择要写回的操作。
- **本机存储**　授权码、刷新令牌和模型密钥由[加密凭据库](docs/credentials.md)管理。**邮件正文、附件和会话所在的 SQLite 数据库未加密**，请妥善保管[数据目录与备份](docs/user-guide.md#数据目录与备份)。
- **模型访问**　使用外部模型时，获准的邮件内容会发送给所选服务商，调用可能产生费用。可先在[权限管理](docs/ai-permissions.md)中检查读取范围和审批条件，再到「AI 助手 → 用量与限额」设置调用上限。模型起草的回复需由你核对并发送。

## 从源码运行

本仓库包含完整客户端、测试、打包工具和[发行流程](docs/distribution.md#正式发布)。使用 rustup 安装仓库指定的 [Rust 1.101.0](rust-toolchain.toml)，并准备 Python 3.9 及以上版本、Node.js 24 和 npm。macOS 需要 Xcode 命令行工具，制作 DMG 前需[安装镜像布局工具](docs/distribution.md#macos-镜像构建)，Windows 需要 MSVC x64 工具链、Windows SDK 和 WebView2 Runtime。制作 Windows 安装器还需 Inno Setup 6.3 或更高的 6.x 版本。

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

首次检出或前端变更后，直接使用 Cargo 前请先运行 `python3 scripts/frontend.py --ci`。`cargo run --locked` 在隔离的开发目录运行。`cargo build --release --locked` 编译正式程序，运行它会访问正式邮箱目录。生成可分发的安装包请使用 `python3 scripts/build.py`。

项目采用 Rust 2024、Tauri 2、Vue 3、TypeScript、Tokio 和 SQLite。桌面入口位于 [src/main.rs](src/main.rs)，界面位于 [frontend/](frontend/)，宿主位于 [owl-tauri](crates/owl-tauri/)，业务模块位于 [crates/](crates/)。开发前可查阅[架构说明](docs/architecture.md)、[设计规范](docs/design-system.md)、[桌面模块](docs/desktop-modules.md)、[邮件排版](docs/mail-rendering.md)和[交付检查](docs/commercial-release.md)。

如需更新图标，可在 macOS 上运行 `python3 scripts/build_icons.py`，从[图标原图](assets/owl-icon.png)生成各平台资源。

## 许可与贡献

Owl 公开完整客户端源码，使用范围受[许可条款](LICENSE)限制。对于四川方寸星图科技有限公司有权许可的 Owl 自有部分，请根据用途选择以下一份完整许可。

- [PolyForm Noncommercial 1.0.0](licenses/PolyForm-Noncommercial-1.0.0.txt) 允许符合条款的非商业使用、修改和分发。分发时须保留指定通知和许可。
- [PolyForm Internal Use 1.0.0](licenses/PolyForm-Internal-Use-1.0.0.txt) 允许为自身及所在公司的内部经营使用和修改，不授予分发权。

超出所选许可范围的用途请参阅[商业授权说明](COMMERCIAL.md)。[品牌使用](TRADEMARK.md)、[第三方声明](NOTICE)、[第三方许可](THIRD_PARTY_LICENSES.txt)及[对应源码与兼容补丁](THIRD_PARTY_SOURCES.md)分别适用。

提交改动前请阅读[贡献指南](CONTRIBUTING.md)和[贡献许可协议](CLA.md)。报告问题时请使用模拟邮件，移除真实地址、正文和凭据。

**软件作者** 方寸星图 · © 2026 [四川方寸星图科技有限公司](https://www.syngtu.com)
