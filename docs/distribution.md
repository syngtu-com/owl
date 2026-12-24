# Owl 下载与构建来源

## 安装与升级

在 [GitHub Releases](https://github.com/syngtu-com/owl/releases) 按系统下载一个 Owl 安装包。macOS Apple Silicon 对应 Owl-v版本-macos-arm64.zip，Windows x64 对应 Owl-v版本-windows-x64.zip。对照同一版本的 SHA256SUMS.txt 核验下载文件。macOS 可使用 shasum -a 256，Windows 可使用 Get-FileHash。

退出原 Owl，备份本地存储和初始目录中的 storage.json，再替换应用。官方 Owl 沿用原 Owl 的应用标识 com.owl.desktop、系统凭据域和数据位置。保留自定义的 OWL_DATA_DIR。系统可能再次请求凭据访问许可。首次使用时逐条升级，已升级的凭据无法由旧程序直接读取。详见[凭据与签名](credentials.md)。无需为未来的服务权益更换客户端。当前本机功能和自备模型密钥的使用方式保持不变。

## 源码与构建

发行标签和官方 ZIP 根目录的 `source.rev` 指向完整客户端的公开提交。自行构建时，源码归档或有未提交改动的工作区不写该文件。公开工作流仅验证和生成验收产物。许可证、第三方声明和必要源码随包提供。

| 构建方式 | 应用标识 | 默认目录 | 初始目录变量 |
| --- | --- | --- | --- |
| `python3 scripts/build.py` | com.owl.desktop | Owl | OWL_DATA_DIR |
| `python3 scripts/dev.py` | com.owl.desktop.development | Owl Development | OWL_DEVELOPMENT_DATA_DIR |

不要把不同身份指向同一目录，也不要手动搬移凭据库。两个实例同时连接相同邮箱可能重复触发自动化。

发行构建通过 `scripts/compile_release.py` 映射本机源文件和依赖目录。打包会核对程序中是否仍有本机路径，并排除 macOS 文件扩展属性。自行编译用于分发时请使用上表中的构建脚本。

体积检查、报告位置和回归方法见[发行体积与性能回归](size-budget.md)。
