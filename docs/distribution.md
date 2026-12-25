# Owl 下载与构建来源

## 版本与数据

Owl 1.0.0 的正式版和开发版分别使用独立的数据目录与系统凭据域。安装不会自动导入、合并或删除其他目录。

## 安装与升级

从 [GitHub Releases](https://github.com/syngtu-com/owl/releases) 选择对应平台。请核对同一发布页中的同名 `.sha256` 或 `SHA256SUMS.txt`。macOS 使用 `shasum -a 256 文件名`，Windows 使用 `Get-FileHash 文件名`。

| 平台 | 安装版 | 压缩版 |
| --- | --- | --- |
| macOS 13+ Apple Silicon | 打开 `Owl-v版本-macos-arm64.dmg`，将 Owl 拖入“应用程序” | 解压 `Owl-v版本-macos-arm64.zip` 后移动 Owl.app |
| Windows x64 | 运行 `Owl-v版本-windows-x64-setup.exe`，安装到当前用户的 Programs 目录 | 完整解压 `Owl-v版本-windows-x64.zip`，运行 Owl.exe |

### 应用内升级

正式版在启动约 15 秒后、此后每 12 小时请求一次 GitHub 的最新稳定版元数据。在「设置 → 关于 Owl」关闭自动检查后仍可手动检查。请求不包含邮箱地址、邮件内容、凭据或设备标识。开发版仅可手动查询并查看发布页。

发现新版时点击状态栏「有新版本」，或在关于页选择「下载更新」。应用按当前平台匹配 DMG 或安装 EXE，并核对 GitHub 记录的 SHA-256、独立校验文件、实际字节数和文件摘要。摘要只能校验内容一致性，不能替代独立签名。检查或下载失败时可重试或查看发布页。仅有 ZIP 的历史版本仍可手动安装。

保存工作并备份数据后再确认安装。macOS 会只读挂载 DMG，并核对应用标识、版本、可执行文件名和代码签名，可写位置使用同卷交换后重启。在只读位置运行时请按提示手动安装。Windows 标准安装版等待原程序正常退出，升级完成后重新打开。便携副本启动交互安装向导，原目录不会自动删除，后续请使用开始菜单中的 Owl。

### macOS 下载提示

当前发行工作流使用临时签名，未配置 Apple Developer ID 签名和公证。本机开发证书只供本地验证。下载后，macOS 可能提示无法验证开发者或阻止启动。核对下载来源、标签和摘要，按 [Apple 安全说明](https://support.apple.com/zh-cn/102445) 判断是否继续。摘要用于检查文件一致性，不能证明发布者身份。若提示软件会损坏电脑，请停止安装。

### 替换已有安装

退出 Owl 并备份实际存储目录及初始目录中的 storage.json 和 credentials.sqlite。正式版使用应用标识 com.owl.desktop。保留自定义的 OWL_DATA_DIR。系统可能再次请求凭据访问许可。首次使用时逐条升级，已升级的凭据无法由旧程序直接读取。详见[凭据与签名](credentials.md)。

## 源码与构建

发行标签和官方 ZIP 根目录的 `source.rev` 指向完整客户端的公开提交。自行构建时，源码归档或有未提交改动的工作区不写该文件。提交与合并请求只验证代码，手动运行构建工作流生成验收包。许可证、第三方声明和必要源码随包提供。

| 构建方式 | 应用标识 | 默认目录 | 初始目录变量 |
| --- | --- | --- | --- |
| `python3 scripts/build.py` | com.owl.desktop | Owl | OWL_DATA_DIR |
| `python3 scripts/dev.py` | com.owl.desktop.development | Owl Development | OWL_DEVELOPMENT_DATA_DIR |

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

## 正式发布

1. 在仓库设置中限制 `v*` 标签的创建、修改和删除。设置 `public-release` 环境的版本标签限制和审批人。按需配置[桌面 OAuth](oauth.md)。发布使用当前仓库的临时令牌。核对 macOS 签名、公证和 Windows 运行库交付条件，构建通过不代表已完成公证。
2. 从已审查的 `main` 提交构建。核对版本号、锁文件和[许可清单](commercial-release.md)，运行完整测试与双平台验收。手动运行 [Owl 客户端验证](../.github/workflows/build.yml) 只生成验收产物。核对空邮箱首次启动和已有版本升级。
3. 获得发行授权后，在对应提交新建与 Cargo 版本完全一致的轻量标签，如 `v1.0.0`。[正式发布工作流](../.github/workflows/release.yml) 校验标签、版本与主分支历史，复用只读构建任务。移动或删除标签不会发布。普通提交、合并请求和手动验收没有发布权限。
4. 两个平台从同一提交打包，安装包内的 `source.rev` 必须一致。macOS 用 hdiutil 生成并回挂 DMG，Windows 用 Inno Setup 6.3+ 的 ISCC.exe 生成当前用户安装器，在临时运行器逐文件验证首次安装、覆盖安装并卸载。两个安装包均从已检查的 ZIP 派生。平台任务为四个文件分别生成 .sha256，汇总任务复算后生成 `SHA256SUMS.txt`。汇总和发布时均对照标签对应的源码，逐项核验随包许可、第三方材料和图标。只有最后的发布作业申请 `contents: write`。它先创建草稿，核对两份 ZIP、DMG、安装 EXE、五个校验文件与标签后再公开。
5. 发现同名版本、已有草稿或校验冲突时停止。保留现场，核对标签、提交和上传记录。不要移动旧标签、覆盖历史发行或自动删除草稿。交付说明变更时复核 `DISTRIBUTION.md`，并按 LF 换行更新 `scripts/publish.py` 中的 `README_SHA`。
