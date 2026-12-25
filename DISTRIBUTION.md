# Owl

macOS Apple Silicon 请打开 DMG，将 Owl.app 拖入“应用程序”。Windows x64 请运行 setup.exe。也可下载对应平台的 ZIP，Windows 需解压整个目录，保留运行库并启动 Owl.exe。请用同名 .sha256 或 SHA256SUMS.txt 核对安装包。

正式版会在启动约 15 秒后向 GitHub 检查稳定版，之后每 12 小时检查一次。「设置 → 关于 Owl」可关闭自动检查或手动检查。下载与安装都需要确认。Windows 便携版会打开安装向导，原目录保留。
当前 macOS 发行工作流未配置 Apple Developer ID 签名及公证，系统可能阻止首次打开。请核实下载来源和 SHA256SUMS.txt，并阅读 [Apple 安全说明](https://support.apple.com/zh-cn/102445)。

首次使用可在设置中添加邮箱。升级前请退出原 Owl，备份实际邮件目录和初始目录（包括 storage.json 与 credentials.sqlite）。沿用现有 OWL_DATA_DIR、自定义存储路径和系统凭据域。系统可能再次请求访问授权。请勿清除系统主密钥，或让不同身份的程序共用数据库。

本包与对应版本的[完整客户端源码](https://github.com/syngtu-com/owl)使用相同的功能和许可。发布页标签指向构建所用的公开提交。
[两份许可任选其一](LICENSE) · [授权范围](COMMERCIAL.md) · [第三方声明](NOTICE) · [第三方许可](THIRD_PARTY_LICENSES.txt) · [对应源码](THIRD_PARTY_SOURCES.md)
