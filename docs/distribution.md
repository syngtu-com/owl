# Owl 下载与构建来源

## 版本与数据

Owl 2.0.0 延续 1.0.6 的数据格式和应用身份。正式版和开发版分别使用独立的数据目录与系统凭据域。安装不会自动导入、合并或删除其他目录。

### 从 v1.0.6 覆盖升级

1. 保存草稿，从托盘或菜单栏完全退出。按[备份说明](user-guide.md#数据目录与备份)备份数据和初始目录，尤其要保留自定义存储位置的指向。先保留升级前备份，确认迁移结果后再处理旧文件。
2. 在同一系统用户下覆盖安装。macOS 替换“应用程序”内原来的 Owl，Windows 使用原安装位置。原来使用便携版时，先解压到新目录并保留原有的 `OWL_DATA_DIR` 配置。
3. 首次打开核对邮箱范围、草稿正文和附件、签名与模板、待办、AI 配置及自动化范围。看不到原有邮箱时，先检查是否启动了开发版，并到“设置 → 本地存储 → 存储位置”核对路径。不要在空库中重新添加账户或清理原有目录。
4. 如需回退，退出所有版本，先单独备份升级后新增的数据，再用旧版配合升级前的备份恢复。凭据的可用性还取决于系统凭据库。

### 分级升级验收

[升级范围脚本](../scripts/upgrade_plan.py)只读查询已公开的稳定发行，按发布时间选择最近一版，跳过草稿、预发布与本轮候选本身。它核对轻量标签并锁定完整提交号。无法确定上一稳定版、固定标签指向异常或样本缺失且无法重新生成时，验收停止。可在 GitHub Actions 的运行摘要中查看原因、基线、提交号、样本复用及每一阶段的结果。

| 层级 | 运行条件 | 验收范围 |
|---|---|---|
| P0 | 每个正式候选 | macOS 和 Windows 从上一公开稳定版升级，写回草稿并重开 |
| P1 | 跨主版本、存储、迁移、账号、安装、原生代码、依赖变更、未分类改动或历史不完整 | 追加已适用的 v1.0.6、v2.0.0、v2.0.4，按版本去重。安装升级验收也运行这组检查 |
| P2 | 北京时间每周一 04:37，或手动运行「Owl · 变更验证」 | 周检只跑两平台存储回归，手动运行还执行安装升级验收。两者都不生成正式候选 |

分级比较上一稳定版与本次提交的完整 Git 快照，跨目录重命名同时检查新旧路径。单纯改动版本号、发行说明、文档、语言资源、界面样式等可只跑 P0。最近一次周检未成功时，下一个正式候选即使只改文案也必须在两个平台通过全套历史检查。任何基线失败都会阻止汇总候选包。

[合成库脚本](../scripts/compatibility.py)在 Linux 统一准备模拟邮件库和运行日志库。按历史提交、生成器源码及 14 天有效期校验缓存，缺失或损坏时只重新生成受影响的版本。只传递数据库备份和清单，按本轮产物编号下载并核对产物、清单与两份数据库的 SHA-256。平台只运行当前源码编译的存储验收程序，在独立副本上验证原信、分页索引、译文与摘要、助手记录、通知与规则、草稿回写、附件字节、数据库完整性和外键。对已有兼容性记忆的版本额外核对同步偏好。样本不使用真实邮箱、凭据或模型，不进入安装包。

本机已有历史提交和锁定依赖时，在仓库根目录运行 `python3 scripts/compatibility.py --all` 离线复查固定基线。使用 `--from-version 2.0.0` 可单独验证一版，默认仍为 v1.0.6。追加 `--refresh` 可强制重新生成。若本轮样本产物已失效，重新运行该提交的完整验收。

## 隔离进程验收

`owl-sandbox` 使用同一份 Owl 可执行文件的独立子进程入口，无需另外安装服务。Windows x64 MSVC 发行构建静态链接 CRT，避免为子进程放宽用户目录或旁载 DLL 的访问权限。macOS 使用系统提供的纯计算策略，底层 `sandbox_init` 接口已被 SDK 标记为弃用。系统升级后须重新验证可用性，失败时禁止回退到宿主解析。

运行包内主程序并传入 `--check-isolation`，将使用内置合成邮件和图片实际启动两个受限通道。该命令不初始化窗口或邮箱，成功返回 0，自检失败返回 72。完整隔离回归另用 `cargo run --locked -p owl-sandbox --example isolation`，验证普通临时文件、回环网络、环境变量、复用、回收及故障恢复。

Windows x64 在本机运行 `python scripts/sandbox_checks.py --target x86_64-pc-windows-msvc` 可复现 CI 的启动失败和隔离验收。`scripts/test.py` 还会检查客户端集成，`scripts/smoke.py` 对发行程序执行自检。运行前先构建同一目标的沙箱样例，确保监控程序与被测程序来自同一份代码。

Windows 监控程序先记录 System 和 Application 日志位置，运行期间检查异常弹窗，退出后继续观察 2 秒，再按宿主 PID 检查残留的沙箱子进程。与被测程序或 `owl-sandbox.exe` 相关的新增系统事件 26、应用事件 1000、1001、1002、异常弹窗、残留进程、超时或查询失败都会阻止通过。历史事件不计入本轮。检查不会清空事件日志、关闭用户窗口或修改系统错误报告设置。

## 安装与升级

升级前请保存草稿，从托盘退出旧版并备份数据。Windows x64 需要 Microsoft Edge WebView2 Runtime，macOS 使用系统 WebKit。最终用户无需安装 Node.js。开发和打包需 Node.js 24、npm 及锁定的 Rust 工具链。正式构建在编译 Rust 前执行 `python3 scripts/frontend.py --ci`，将前端嵌入可执行程序。

Save drafts, quit the old version from the tray and back up local data before upgrading. Windows x64 requires the Microsoft Edge WebView2 Runtime. macOS uses system WebKit. Node.js is only needed for development and packaging.

从 [GitHub Releases](https://github.com/syngtu-com/owl/releases) 选择对应平台。请核对同一发布页中的同名 `.sha256` 或 `SHA256SUMS.txt`。macOS 使用 `shasum -a 256 文件名`，Windows 使用 `Get-FileHash 文件名`。

| 平台 | 安装版 | 压缩版 |
| --- | --- | --- |
| macOS 13+ Apple Silicon | 打开 `Owl-v版本-macos-arm64.dmg`，将 Owl 拖入“应用程序” | 解压 `Owl-v版本-macos-arm64.zip` 后移动 Owl.app |
| Windows x64 | 运行 `Owl-v版本-windows-x64-setup.exe`，安装到当前用户的 Programs 目录 | 完整解压 `Owl-v版本-windows-x64.zip`，运行 Owl.exe |

新版 DMG 默认显示 Owl 和 Applications 两个图标。顺着箭头将 Owl 拖入 Applications 即可。要查阅许可与第三方声明，请在 Finder 中右键点按 Owl，选择“显示包内容”，打开 `Contents/Resources`。启用显示隐藏文件时，还可以看到镜像布局文件和正式包的源码版本记录。

**Windows 安装与升级**　先保存工作并备份数据。手动安装时，若提示 Owl 正在运行，确认后安装器会请求正常退出并等待。若未能退出，请检查写信窗口和后台任务，从托盘选择「退出 Owl」，再重试。安装器不会强制结束进程。安装后从开始菜单启动，不要同时运行旧便携版。

**邮箱网络**　在「设置 → 代理设置」选择系统代理、HTTP CONNECT 或 SOCKS5，勾选要使用代理的邮箱。使用 VPN 时由系统控制路由。详见[邮箱代理与登录](user-guide.md#邮箱代理与登录)。

**通知与后台运行**　新到未读邮件、待办到期、未读数字和关闭窗口后继续运行默认开启。可在「设置 → 通知管理」逐项关闭，升级保留已保存的选择。写信时请先保存或关闭编辑器，处理未保存的规则后再关窗。关窗时释放界面与邮件列表，同步、提醒和已启用的自动化继续运行。可从托盘、菜单栏、程序坞或 Windows 快捷方式恢复会话。横幅、声音和锁屏显示请在系统设置中调整。邮件通知只显示本轮新增数量，待办通知不显示标题。关闭系统通知不影响应用内到期提示。退出 Owl 后不再同步或检查到期事项。

### Installation and notifications

**Installation and updates**  Verify the SHA-256 checksum, save your work and back up both your original and active data folders before updating. On macOS 13+ (Apple Silicon), quit Owl, open the DMG and drag Owl to Applications. This build is not signed with Developer ID or notarized. Check the source before opening it. On Windows x64, run the setup EXE. If Owl is running, allow setup to request a normal exit. If it cannot close, finish pending work, quit from the tray and retry. Launch Owl from the Start menu. For a portable copy, extract the entire ZIP and keep the runtime files together. Do not run both copies at once.

**Mail connections**  In Settings → Proxy Settings (设置 → 代理设置), choose the system proxy, HTTP CONNECT or SOCKS5 and select individual mailboxes. VPN routing is managed by your operating system. Browser sign-in follows the browser’s own settings.

**Notifications**  New unread mail alerts, due task reminders, unread badges and background operation are on by default. Turn each off individually in Settings → Notification Management (设置 → 通知管理). Updates preserve saved preferences. Save or close the draft editor and resolve pending rule changes before closing the window. Owl releases both the interface and the in-memory mail list. Sync, reminders and enabled automation continue in the background. Reopen your session from the system tray, menu bar, Dock or Windows shortcut. Use the test button to check delivery. Manage banners, sound and lock screen visibility in system settings. Mail notifications show a count and task alerts omit the title. In-app reminders still work when system alerts are off. Quitting Owl stops synchronization and reminders.

### 应用内升级

正式版在启动约 15 秒后、此后每 12 小时请求一次 GitHub 的最新稳定版元数据。GitHub API 请求失败时，客户端改用同一官方仓库的稳定版页面和附件信息，仍会核对版本、大小和 SHA-256。在「设置 → 关于 Owl」关闭自动检查后仍可手动检查。请求不包含邮箱地址、邮件内容、凭据或设备标识。开发版仅可手动查询并查看发布页。

发现新版时点击底栏的新版本号，或打开「设置 → 关于 Owl」。保存工作并备份数据后，点击「安装更新」，再确认「下载并安装」。如遇编辑或同步提示，请按页面说明处理或等待，按钮恢复后再手动安装。关闭底栏提示不会解除安装限制。应用按当前平台匹配 DMG 或安装 EXE，并核对 GitHub 记录的 SHA-256、独立校验文件、实际字节数和文件摘要。摘要只能校验内容一致性，不能替代独立签名。检查或下载失败时可重试或查看发布页。仅有 ZIP 的历史版本仍可手动安装。

macOS 会只读挂载 DMG，并核对应用标识、版本、可执行文件名和代码签名，可写位置使用同卷交换后重启。在只读位置运行时请按提示手动安装。Windows 标准安装版等待原程序正常退出，升级完成后重新打开。便携副本启动交互安装向导，原目录不会自动删除，后续请使用开始菜单中的 Owl。

### 升级文件清理

Owl 在系统临时目录内单独管理升级下载。每个任务登记文件身份、版本、长度和 SHA-256。正式版启动约 5 秒后检查一次，约 1 分钟后重试，之后每小时检查。只在应用运行时执行。正在使用、身份不符、存在额外文件或链接的项目会跳过。中断残留从最后写入起保留至少 24 小时。通过浏览器下载的文件、旧版未登记的残留、备份及便携副本由用户管理。

- **macOS** 在交换应用之前登记同卷目录身份。新程序启动后，核对交换记录、两份应用的身份与签名，再逐项移除已确认的旧包。旧包夹有个人文件、签名异常或无法确认归属时保留。未完成登记的意外中断目录不会按名称批量清空。
- **Windows** 标准安装目录内，每个版本随安装器附带一份 MSVC 运行库清单。升级后只回收旧清单中存在、新清单已移除且内容与旧摘要一致的同目录运行库。无清单的历史文件、修改过的文件及普通个人文件不会据此删除。便携版不会清理安装目录。

### macOS 下载提示

v1.0.3 使用临时签名。从 v1.0.4 起，macOS 正式候选包使用独立的固定自签名证书，未使用 Apple Developer ID 签名和公证。固定证书用于保持跨版本的签名身份，不能保证消除钥匙串弹窗。无需安装或信任额外的根证书。下载后，macOS 可能提示无法验证开发者或阻止启动。核对下载来源、标签和摘要，按 [Apple 安全说明](https://support.apple.com/zh-cn/102445) 判断是否继续。摘要用于检查文件一致性，不能证明发布者身份。若提示软件会损坏电脑，请停止安装。

### 替换已有安装

退出 Owl 并备份实际存储目录及初始目录中的 storage.json 和 credentials.sqlite。正式版使用应用标识 com.owl.desktop。保留自定义的 OWL_DATA_DIR。系统可能再次请求凭据访问许可。首次使用时逐条升级，已升级的凭据无法由旧程序直接读取。详见[凭据与签名](credentials.md)。

## 源码与构建

发行标签和官方 ZIP 根目录的 `source.rev` 指向完整客户端的公开提交。自行构建时，源码归档或有未提交改动的工作区不写该文件。普通提交和合并请求只验证代码，手动运行构建工作流生成独立验收包。官方主分支上的发版提交会生成可以直接发布的候选包。许可证、第三方声明和必要源码随包提供。

| 构建方式 | 应用标识 | 默认目录 | 初始目录变量 |
| --- | --- | --- | --- |
| `python3 scripts/build.py` | com.owl.desktop | Owl | OWL_DATA_DIR |
| `python3 scripts/dev.py` | com.owl.desktop.development | Owl Development | OWL_DEVELOPMENT_DATA_DIR |

### macOS 镜像构建

制作 DMG 前，在仓库根目录创建并启用独立的 Python 环境。后续构建可复用该环境。开发版及 Windows 构建无需安装这些工具。

```sh
python3 -m venv target/dmg-venv
. target/dmg-venv/bin/activate
python3 -m pip install --only-binary=:all: --require-hashes -r scripts/requirements-dmg.txt
python3 scripts/build.py
```

镜像沿用 ZIP 中已签名的 `Owl.app`。构建脚本使用 Xcode 命令行工具生成标准和 Retina 分辨率的箭头背景，用 `ds-store` 和 `mac-alias` 写入 Finder 视图和背景引用。工具仅在打包时使用。回挂只读成品时核验可见项目、快捷方式、图标坐标、背景引用、应用内容和签名。

### 构建身份与路径

默认 Cargo 调试构建与 `scripts/dev.py` 使用相同的开发身份，标准 Release 构建使用正式身份。测试时请使用开发版或临时目录。不要把不同身份指向同一目录，也不要手动搬移凭据库。两个实例同时连接相同邮箱可能重复触发自动化。

发行构建通过 `scripts/compile_release.py` 映射本机源文件和依赖目录。打包会核对程序中是否仍有本机路径，并排除 macOS 文件扩展属性。自行编译用于分发时请使用上表中的构建脚本。

体积检查、报告位置和回归方法见[发行体积与性能回归](size-budget.md)。

## 开发环境

从源码根目录运行 `python3 scripts/dev.py`。已有开发应用正在运行时，先保存草稿并正常退出。只编译时使用 `--build-only`。开发版不读正式邮箱，禁止让多个身份共用数据目录。

可选的本机配置通过 `git config --local` 设置，目录必须是绝对路径。未配置或本机目录不存在时，使用默认开发包位置与内置模拟样本。环境变量优先于本机配置。

| 本机配置项 | 可选环境变量 | 作用 |
| --- | --- | --- |
| `owl.developmentBundleDir` | `OWL_DEVELOPMENT_BUNDLE_DIR` | macOS 开发应用的已有父目录，默认使用 `target/debug` |
| `owl.developmentSamples` | `OWL_DEVELOPMENT_SAMPLES` | 仅向调试构建提供离线样本目录，沿用严格的账号和主机检查 |

## 按变更范围验证

[Owl · 变更验证](../.github/workflows/build.yml) 在 `main` 推送、PR 和手动运行时启动。先看运行摘要中的实际验证范围和提交号。每次都在 Linux 检查公开文件边界、文档相对链接、五种语言的 README、截图与分级规则。文档验证结束后，灰色的桌面任务表示已跳过，无需等待运行器。

| 范围 | 常见改动 | 额外验证 |
| --- | --- | --- |
| 文档验证 | README、普通文档、产品 PNG、截图白名单与公开文件测试 | 无需桌面运行器 |
| 前端验证 | 普通 Vue 组件、样式、前端测试与组件预览 | Linux 执行类型检查、生产构建和 Chromium、WebKit 测试 |
| 客户端验证 | Rust 业务、依赖锁、邮件渲染、工作流和未知路径 | macOS 与 Windows 测试、沙箱验证和调试编译 |
| 调度规则回归 | 变更验证工作流、分级或候选识别脚本 | 双平台客户端验证，并运行一次 Linux 前端验证 |
| 安装升级验收 | 安装器、沙箱、存储、系统集成、安装包内的 `DISTRIBUTION.md`，或手动运行 | 双平台构建验收包，检查历史数据升级、DMG、Windows 安装和卸载 |
| 每周升级回归 | 默认分支定时运行 | 双平台全套升级验证，不打包 |
| 正式候选构建 | 符合发行条件的主分支发版提交 | 双平台分级升级验证、正式构建与安装验收，生成唯一候选包 |
| 正式发布 | 首次推送已验收提交的版本标签 | Linux 复核候选文件，等待审批后发布 |

[分级规则](../scripts/ci_plan.py) 比较推送前后的完整快照，PR 使用共同祖先至分支最新提交的差异。重命名同时检查旧路径和新路径。混合变更取最高等级，历史不全时执行安装升级验收。浏览器验证无法覆盖系统输入、托盘或原生窗口，涉及这些行为时可在 Actions 手动运行完整验收。普通验收不加载发行签名和桌面 OAuth 参数，也不能用于正式发布。

日常提交首行使用版本号、分类与短说明，例如 `v2.0.0 [DOC] 更新截图`。运行标题使用 `[DOC]`、`[UI]`、`[NATIVE]` 或默认的客户端验证分类。PR 显示编号。只有准备正式候选时才将版本号单独放在首行，在正文使用 `[RELEASE]`。分类仅帮助识别标题，不能改变实际检查范围、签名权限或发布资格。排查时核对提交号与运行摘要，审批只针对对应的版本标签。

## 正式发布

从 v1.0.3 之后的版本起，先在主分支构建并验收正式候选包，标签流程只复核和发布原文件。v1.0.3 的原始产物为标签工作流生成的 `release-assets`。

### macOS 发行签名

在官方仓库的 `macos-signing` 环境仅允许 `main` 分支，禁止标签和其他分支。用环境 Secrets 保存加密 P12 的单行 Base64（`OWL_MACOS_P12`）及独立密码（`OWL_MACOS_P12_PASSWORD`），用环境变量 `OWL_MACOS_SELF_SIGN_SHA1` 保存 40 位叶证书指纹。此处的指纹用于 macOS 身份选择和指定要求，发行文件仍用 SHA-256 校验。不要把这些配置放在仓库级 Secrets、普通验证环境 `build-checks` 或公开发布环境。维护者应在仓库之外分别备份加密证书和密码。

只有官方主分支发版提交的 macOS 候选打包步骤使用上述密钥。托管运行器临时导入签名身份，限制签名工具访问，检查应用标识、叶证书和签名完整性，最后恢复钥匙串搜索列表并销毁本次临时钥匙串。签名材料缺失或校验失败时停止，禁止每次构建重新生成证书或退回临时签名。手动验收不使用发行证书。正式发布仍仅复用已验收产物。

### 准备候选包

1. 保护 `main` 和 `v*`，限制标签的创建、修改和删除。保留 `public-release` 的标签限制和审批人。核对仓库变量 `OWL_MICROSOFT_CLIENT_ID` 和 [桌面 OAuth](oauth.md) 配置，检查 macOS 签名、公证及 Windows 运行库交付条件。
2. 更新 `Cargo.toml`、`Cargo.lock`、[许可清单](commercial-release.md)和 `scripts/publish.py` 的 `RELEASE_NOTES`。发版提交首行单独写版本号，如 `v1.0.4`，与 Cargo 版本一致。核对本地和远端标签、发行及草稿，完成本机测试和升级验收后正常推送到官方 `main`。
3. [Owl · 变更验证](../.github/workflows/build.yml)仅为上述发版提交启用正式编译，桌面 OAuth 参数只传入该步骤。`compile_release.py --official` 会核对 Owl 已登记的 Microsoft 应用编号摘要，缺失或不匹配时终止候选构建。普通提交和 PR 按变更范围验证，手动触发仅生成验收包。已发布版本的后续维护提交不会重复生成正式候选包。
4. macOS Apple Silicon 和 Windows x64 分别编译一次正式程序，从已检查的 ZIP 派生 DMG 和安装 EXE。macOS 使用 hdiutil 回挂检查并验证实际升级。Windows 使用 Inno Setup 6.3+ 在临时运行器验证首次安装、覆盖安装、卸载和程序身份。两份 ZIP 中的 `source.rev` 都必须等于完整提交号。
5. 等待 `macos-arm64`、`windows-x64` 和 `candidate` 全部成功。汇总任务复算四个安装文件的单项 SHA-256，生成 `SHA256SUMS.txt`，检查许可、图标和版本，将九个文件保存为 `candidate-<版本标签>-<完整提交号>-<运行尝试编号>`，保留 14 天。记录运行链接和产物编号。

### 批准并发布

1. 获得发行授权后，确认候选产物仍有效，主分支提交号一致且没有同名冲突。在已验收的确切提交上创建轻量标签，仅推送这个标签。禁止强推、移动和删除标签。
2. [Owl · 正式发布](../.github/workflows/release.yml)仅由新标签触发。Linux 只读任务验证标签、版本和主分支历史，按仓库、工作流、事件、分支和提交查找唯一的成功候选运行。核对两平台正式编译和安装验收记录，锁定运行及产物编号。下载时检查 GitHub 产物摘要，再按标签源码检查九个原文件及全部校验值。此阶段不重新编译或生成安装包。
3. 在 `public-release` 审批通过后，发布任务按编号读取已复核的同一批文件并再次校验。仅此任务拥有 `contents: write`，使用当前仓库的临时令牌。创建草稿、上传并核对九个附件和远端标签后公开。

创建草稿时只引用已经核验的 `tag_name`，不指定 `target_commitish`。当标签提交与默认分支的工作流文件不同时，显式指定提交可能触发 [GitHub 的额外工作流写权限检查](https://docs.github.com/en/rest/releases/releases#create-a-release)。创建草稿前后和公开前均核对远端轻量标签与已验收提交一致。

### 重试与异常处理

- 审批通过只代表允许执行发布任务。若创建草稿返回 403，按日志中的接口、错误类别和请求编号排查限流、作业权限、标签状态及仓库策略。先确认是否已有同名草稿或公开版本。仅在无冲突且故障已消除后重试失败的发布作业。重跑旧标签仍使用原提交的脚本，不能加载主分支的新修复。不要扩大令牌权限或取消审批。

- 运行器未分配或单个平台失败时，在原运行中重试该作业及依赖项。保留另一平台的成功结果。修改源码后须重新验证新提交。
- 候选产物过期或被删除时，重跑原提交的完整主分支验证。若标签已推送，恢复候选包后重跑原标签工作流的只读核对任务及其依赖项。不要重新打标签，也不要使用手动验收包或其他提交的文件代替。
- 来源不唯一、摘要不一致、同名发行或草稿存在时停止并保留现场。交付说明变更时复核 `DISTRIBUTION.md`，按 LF 换行更新 `scripts/publish.py` 中的 `README_SHA`。
