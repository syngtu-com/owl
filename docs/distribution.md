# Owl 下载与构建来源

## 安装与升级

在 [GitHub Releases](https://github.com/syngtu-com/owl/releases) 按系统下载一个 Owl 安装包。macOS Apple Silicon 对应 Owl-v版本-macos-arm64.zip，Windows x64 对应 Owl-v版本-windows-x64.zip。对照同一版本的 SHA256SUMS.txt 核验下载文件。macOS 可使用 shasum -a 256，Windows 可使用 Get-FileHash。

退出原 Owl，备份本地存储和初始目录中的 storage.json，再替换应用。官方 Owl 沿用原 Owl 的应用标识 com.owl.desktop、系统凭据域和数据位置。保留自定义的 OWL_DATA_DIR。系统可能再次请求凭据访问许可。首次使用时逐条升级，已升级的凭据无法由旧程序直接读取。详见[凭据与签名](credentials.md)。无需为未来的服务权益更换客户端。当前本机功能和自备模型密钥的使用方式保持不变。

## 源码与构建

核对发行标签和构建所用的源码提交。下载归档包含该提交的源码，随包保留授权条款及第三方声明。

本仓库可独立运行 cargo test --workspace --locked、cargo build --release --locked 和 [README 的打包步骤](../README.md)。不要让多个进程打开同一邮件数据库。

公开仓库的工作流仅执行验证和手动构建，不负责官方发布。构建产物和源码的使用范围请查阅各自附带的 LICENSE、COMMERCIAL.md 及 NOTICE。

体积检查、报告位置和回归方法见[发行体积与性能回归](size-budget.md)。
