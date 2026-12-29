# Owl

**中英文界面随时切换，多邮箱来信一起管理。** 在「设置 → 外观 → 界面语言」选择简体中文或 English。切换界面语言会更新主窗口、独立助手和托盘菜单，保留原信、草稿和已有译文。手动翻译时可另选目标语言。

macOS Apple Silicon 请打开 DMG，将 Owl.app 拖入“应用程序”。Windows x64 请运行 setup.exe。也可下载对应平台的 ZIP，Windows 需解压整个目录，保留运行库并启动 Owl.exe。请用同名 .sha256 或 SHA256SUMS.txt 核对安装包。

正式版会在启动约 15 秒后向 GitHub 检查稳定版，之后每 12 小时检查一次。「设置 → 关于 Owl」可关闭自动检查或手动检查。下载与安装都需要确认。Windows 便携版会打开安装向导，原目录保留。
当前 macOS 发行工作流未配置 Apple Developer ID 签名及公证，系统可能阻止首次打开。请核实下载来源和 SHA256SUMS.txt，并阅读 [Apple 安全说明](https://support.apple.com/zh-cn/102445)。

首次使用可在设置中添加邮箱。升级前请退出原 Owl，备份实际邮件目录和初始目录（包括 storage.json 与 credentials.sqlite）。沿用现有 OWL_DATA_DIR、自定义存储路径和系统凭据域。首次启动会升级本地数据库。如需回退，请使用升级前的备份。系统可能再次请求访问授权。请勿清除系统主密钥，或让不同身份的程序共用数据库。

**Windows 安装与升级**　先保存工作并备份数据。手动安装时，若提示 Owl 正在运行，确认后安装器会请求正常退出并等待。若未能退出，请检查写信窗口和后台任务，从托盘选择「退出 Owl」，再重试。安装器不会强制结束进程。安装后从开始菜单启动，不要同时运行旧便携版。

**通知与后台运行**　在「设置 → 通知管理」分别开启新到未读邮件、待办到期、未读数字和关闭窗口后继续运行。新安装时四项默认开启，升级保留原有选择。开启后可发送测试通知，横幅、声音和锁屏显示请在系统设置中调整。邮件通知只显示本轮新增数量，待办通知不显示标题。关闭系统通知不影响应用内到期提示。退出 Owl 后不再同步或检查到期事项。

## English

**One inbox for all your accounts, in English or Simplified Chinese.** Choose English under 设置 → 外观 → 界面语言 (Settings → Appearance → Language). This updates the main window, the assistant window and the tray menu. Your messages, drafts and saved translations stay unchanged. You can choose a separate target language when translating a message.

**Installation and updates**  Verify the SHA-256 checksum, save your work and back up both your original and active data folders before updating. The first launch upgrades the local database. To go back to an earlier version, restore your pre-update backup. On macOS 13+ (Apple Silicon), quit Owl, open the DMG and drag Owl to Applications. This build is not signed with Developer ID or notarized. Check the source before opening it. On Windows x64, run the setup EXE. If Owl is running, allow setup to request a normal exit. If it cannot close, finish pending work, quit from the tray and retry. Launch Owl from the Start menu. For a portable copy, extract the entire ZIP and keep the runtime files together. Do not run both copies at once.

**Notifications**  In Settings → Notification Management (设置 → 通知管理), enable new unread mail, due tasks, unread badges or background operation individually. All four are on for new installations. Updates keep your preferences. Use the test button to check delivery. Manage banners, sound and lock screen visibility in system settings. Mail notifications show a count and task alerts omit the title. In-app reminders still work when system alerts are off. Quitting Owl stops synchronization and reminders.

本包与对应版本的[完整客户端源码](https://github.com/syngtu-com/owl)使用相同的功能和许可。发布页标签指向构建所用的公开提交。
[两份许可任选其一](LICENSE) · [授权范围](COMMERCIAL.md) · [第三方声明](NOTICE) · [第三方许可](THIRD_PARTY_LICENSES.txt) · [对应源码](THIRD_PARTY_SOURCES.md)
