# Owl 商业交付核对表

本表供维护者逐次记录。代码仓库保留公开条款和空白流程，签字文件、报价、客户名单、许可证书和邮件样本应保存在公司权限受控的位置。

## 授权与产品边界

自有部分按 [LICENSE](../LICENSE) 二选一，内部经营使用和修改可适用 Internal Use。商业分发等超出所选条款的需求请另行取得授权。确认贡献记录、商标权限与第三方材料后再交付。如有单独签署的合同，核对授权范围和有效期。

检查归档包含两份原文、权利声明和来源说明。应用无需联网激活，模型密钥只用于模型服务，现有功能和本地数据不因许可选择变化。

## 依赖更新

在 macOS arm64、项目锁定的 Rust 工具链下更新两平台清单。脚本使用 Python 3.9 以上版本和 Cargo。先获取锁定版本，生成阶段离线运行。

```sh
cargo fetch --locked --target aarch64-apple-darwin --target x86_64-pc-windows-msvc
python3 scripts/licenses.py --generate
python3 scripts/licenses.py --target aarch64-apple-darwin
python3 scripts/licenses.py --target x86_64-pc-windows-msvc
python3 -m unittest discover -s scripts -p 'test_*.py'
```

- 审核 Cargo.toml、Cargo.lock、THIRD_PARTY_LICENSES.txt、third-party/ 中的变动。脚本按两个目标的 normal、build 依赖图汇总，再从目标平台元数据补齐宿主差异，例如 Windows 资源编译器所用的 vswhom、vswhom-sys 和 winreg。清单包含构建工具，不表示它们都随产品分发。新的许可表达式、缺失文本和未知 MPL 包需要人工处理。变更版本时重新生成清单。
- 检查依赖内部另附的图标、字体、数据和原生库。自动收集涵盖包根目录的常见声明文件，不能从 Cargo 元数据推断所有嵌入资产的权利。MPL 组件如有修改需交付实际使用的对应源文件。
- Rig、rust-i18n、pulp 中部分工作区成员未单独附带许可，使用同一仓库同一提交下的根包许可。仅在允许选用 Apache-2.0 且未找到许可文件时附标准 Apache-2.0 正文。特殊来源见下表。
- 每个目标构建后比对原生依赖图。打包检查锁文件和受控文本摘要，再逐个核对 ZIP 顶层与 macOS 应用内的原文。真实平台构建和签名检查独立进行。变更第三方材料后应重新生成并签名，不直接修改已签名应用。

| 来源 | 处理记录 |
| --- | --- |
| [objc2 0.5.3](https://github.com/madsmtm/objc2/blob/5237cbf081d04ef75a1f6a207b4018e7c1ae7438/LICENSE.txt) 与 [0.6.5 许可说明](https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md) | 保留上游 MIT 文本、作者和 SDK 说明。注意新版说明中的 Apple SDK 条款提示 |
| [taffy 0.15.1](https://github.com/DioxusLabs/taffy/blob/0064bd54cbe38bf1d8bcd6ec6ab0704d45fb048a/LICENSE) | 采用对应提交的上游 MIT 文件 |
| [SeaHash 4.1.0](https://crates.io/crates/seahash/4.1.0) | 该版本发布包未附独立许可文件。已按 Cargo.toml 中的 MIT 声明和作者名单附标准 MIT 正文。上游 GitLab 原件本次未能取得，商业交付前复核是否另有署名 |
| [Microsoft 运行库](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files?view=msvc-170) | 逐版本核对可再分发范围，署名和再分发资格不由本仓库的许可扫描证明 |
