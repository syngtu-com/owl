# Owl 商业交付核对表

本表供维护者逐次记录。代码仓库保留公开条款和空白流程，签字文件、报价、客户名单、许可证书和邮件样本应保存在公司权限受控的位置。

## 授权与产品边界

发行前核对源码提交和依赖锁文件。构建产物携带非商业许可和商业授权说明。客户的使用权来自单独签署的合同。程序未启用联网激活或试用倒计时，现有功能和本地数据均不因授权方案改变。API Key 仅用于模型认证。

将来可以在订单中区分个人商用、团队部署、企业支持、私有化交付和 OEM。合同单独记录产品版本、更新期限、用户或设备范围、转授权限制和服务内容。若未来启用付费功能，服务权益、授权主体和有效期需要独立建模，避免通过邮箱地址、模型密钥、Cargo 编译开关或本地可改字段推断授权。授权过期时保留访问、导出本机邮件和用户数据的路径。

## AI 服务扩展

[架构说明](architecture.md) 中的 `owl-license` 仅表达产品能力。当前本地策略开放现有模型功能，预留托管推理、自定义 Skills 和高级工作流。服务端计费、配额和付费激活尚未上线。接入新的权益来源应测试权益到期后仍能访问本地邮件、编辑草稿、管理待办，并确认任何付费等级均无法覆盖用户撤销的邮箱与模型权限。

## 商业交付记录


| 核对事项 | 应留存的依据 |
| --- | --- |
| 自研权属 | 版本、提交标识、职务开发或委托协议、外部贡献授权、图标和资源来源。单一提交人记录也需核验权属 |
| 许可主体 | 签约方和被许可方、单位代表权限、是否包括个人或关联公司、是否可商业分发 |
| 使用范围 | 产品、版本、地域、席位或设备数、期限、升级、支持、修改及再许可条件 |
| 三方规则 | SDK、图标品牌、运行库和模型服务条款。Windows 需核验 Visual Studio 许可和 REDIST 清单，macOS 需核验 Xcode SDK 条款 |
| 数据处理 | 用户同意、邮件处理权限、外发字段和接收方、模型服务商保留规则、适用地域要求 |
| 最终交付 | 安装包摘要、许可清单、适用的源码、合同编号、测试结果、审核人与日期 |

若无法确认某项贡献的商业权利，先取得补充授权或替换。商业交付前由实际权利人和法律顾问审定合同及贡献协议。合同应明确第三方组件按原许可提供，避免排除用户对 MPL 源码的权利。发行时应交付第三方材料。

## 依赖更新

在 macOS arm64、项目锁定的 Rust 工具链下更新两平台清单。脚本使用 Python 3.9 以上版本和 Cargo。先获取锁定版本，生成阶段离线运行。

```sh
cargo fetch --locked --target aarch64-apple-darwin --target x86_64-pc-windows-msvc
python3 scripts/licenses.py --generate
python3 scripts/licenses.py --target aarch64-apple-darwin
python3 scripts/licenses.py --target x86_64-pc-windows-msvc
python3 -m unittest discover -s scripts -p 'test_*.py'
```

- 审核 Cargo.toml、Cargo.lock、THIRD_PARTY_LICENSES.txt、third-party/ 中的变动。脚本按两个目标的 normal、build 依赖图汇总，不将每个构建工具都视为随产品分发。新的许可表达式、缺失文本和未知 MPL 包需要人工处理。变更版本时重新生成清单。
- 检查依赖内部另附的图标、字体、数据和原生库。自动收集涵盖包根目录的常见声明文件，不能从 Cargo 元数据推断所有嵌入资产的权利。MPL 组件如有修改需交付实际使用的对应源文件。
- Rig、rust-i18n、pulp 中部分工作区成员未单独附带许可，使用同一仓库同一提交下的根包许可。仅在允许选用 Apache-2.0 且未找到许可文件时附标准 Apache-2.0 正文。特殊来源见下表。
- 每个目标构建后比对原生依赖图。打包检查锁文件和受控文本摘要，再逐个核对 ZIP 顶层与 macOS 应用内的原文。真实平台构建和签名检查独立进行。变更第三方材料后应重新生成并签名，不直接修改已签名应用。

| 来源 | 处理记录 |
| --- | --- |
| [objc2 0.5.3](https://github.com/madsmtm/objc2/blob/5237cbf081d04ef75a1f6a207b4018e7c1ae7438/LICENSE.txt) 与 [0.6.5 许可说明](https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md) | 保留上游 MIT 文本、作者和 SDK 说明。注意新版说明中的 Apple SDK 条款提示 |
| [taffy 0.15.1](https://github.com/DioxusLabs/taffy/blob/0064bd54cbe38bf1d8bcd6ec6ab0704d45fb048a/LICENSE) | 采用对应提交的上游 MIT 文件 |
| [SeaHash 4.1.0](https://crates.io/crates/seahash/4.1.0) | 该版本发布包未附独立许可文件。已按 Cargo.toml 中的 MIT 声明和作者名单附标准 MIT 正文。上游 GitLab 原件本次未能取得，商业交付前复核是否另有署名 |
| [Microsoft 运行库](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files?view=msvc-170) | 逐版本核对可再分发范围，署名和再分发资格不由本仓库的许可扫描证明 |
