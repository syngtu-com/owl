# Owl 邮箱授权登录

## 用户操作

从 v1.0.6 起，Owl 正式版内置 Microsoft 登录。进入「设置 → 邮箱管理 → 添加邮箱」，无需自行注册应用或填写客户端 ID。

| 邮箱 | 选择入口 | 默认登录范围 |
| --- | --- | --- |
| Outlook.com、MSN、Hotmail、Live | Outlook / Hotmail | 仅个人（`consumers`） |
| Microsoft 365 工作或学校邮箱 | Microsoft 365 | 仅组织（`organizations`） |

点击对应入口即可打开系统浏览器。也可先输入地址。个人邮箱会在本机识别，企业自有域名可直接选 Microsoft 365，或点击「查找配置」并确认识别结果。空地址添加时请选择要添加的账号，已填地址时请核对预填账号。使用正式版默认配置时请核对应用 Owl、发布者域 `syngtu.com` 及授权内容。可在五分钟内重新打开授权页或取消登录。没有收到回调时，取消后可改用设备代码。

Gmail 可选应用专用密码，或点「配置 Google 授权 → 应用配置」填写自己的桌面客户端 ID 与桌面密钥。仅保存配置不会发起登录，也不会保存临时应用参数。

地址留空时，Google 使用已有 Gmail 权限查询当前账户地址。Microsoft 首次快速添加会请求 `openid email profile` 作为地址提示。缺少提示时需要填写实际地址，别名无法验证时请填写正确邮箱重新登录。提示本身不授予访问权，只有 IMAP 身份验证和只读打开收件箱成功后才保存新授权。首次邮件下载在后台完成。重复地址须确认更新，邮箱管理中的「重新登录」可复用原桌面应用配置。

## Microsoft 高级配置与诊断

1. 仅在组织要求使用自有应用或当前构建未预置应用时，打开「设置 → 邮箱管理 → 应用配置」，输入你或组织注册的桌面应用客户端 ID。不要输入密码、应用密钥或其他客户端的 ID。也可在添加邮箱时直接填写。
2. 按应用注册支持的账户类型选择范围。MSN、Hotmail、Live 或 Outlook.com 个人账户可选「仅个人」；工作或学校账号可选「仅组织」。单租户应用选择「指定租户」，输入管理员提供的目录 GUID。支持两种账户的应用可选「个人和组织」。切换范围不会改变应用注册或组织授权。
3. 需要复用时点「保存为本机模板」。本机最多保存 12 组公开 ID 和登录范围。添加下一个邮箱时点「填入」，逐个完成授权。移除模板只删除这组偏好。已有邮箱默认用原应用和范围重新授权，展开「应用配置」可更换。
4. 浏览器登录使用临时回环端口。回调受限时，若应用允许公共客户端流且组织允许，可选择「设备代码登录」。在自己信任的设备打开 [Microsoft 设备验证页](https://microsoft.com/devicelogin)，输入 Owl 当前显示的短码，核对应用与账号。不要使用别人发来的代码或分享自己的短码。取消或到期后重新发起。两种方式共用同一应用和登录范围。
5. 保存后在编辑邮箱页分别点击「检查 IMAP 收件」「检查 SMTP 发件」。检查使用已保存的代理和凭据，必要时会续期。前者只读打开收件箱，后者认证后即退出。认证成功不能保证具体邮件一定能投递。添加前的网络测试仅检查加密连接。

若提示目录不符，先确认个人或组织账号、应用支持的账户类型与目录。回调不符请检查移动和桌面平台配置。需要管理员批准时请联系组织管理员。SMTP 单独失败时检查发件权限、网络和组织的 SMTP AUTH 设置。

## 组织部署

- 运行时同时设置 `OWL_MICROSOFT_TENANT_ID`（目录 GUID）和 `OWL_MICROSOFT_CLIENT_ID`（应用 GUID）锁定 Microsoft 授权。仅设置应用 ID 时提供默认值。配置无效时停止 Microsoft 登录及续期。
- 设置 `OWL_MICROSOFT_DISABLE_DEVICE_CODE=1` 禁用设备代码入口。默认值为 `0`。禁用该流程不会撤销已取得的授权。
- 旧版授权保留 `common`。启用指定租户后，不匹配的旧授权不能继续使用，需展开「应用配置」重新授权。模板不自动替换已登录的应用。
- 这些环境变量控制 Owl 的 Microsoft OAuth 行为，不限制其他邮件协议或客户端。组织应在 Microsoft Entra 中实施访问控制。
- 设备代码流程遵循 [Microsoft 设备授权说明](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-device-code) 和 [RFC 8628](https://www.rfc-editor.org/rfc/rfc8628.html)。Owl 使用内置服务商注册表，授权、轮询和刷新使用同一目录，不接受邮件或模板指定的授权服务器。

## 为发行版本配置应用

| 服务 | 注册要求 | 配置名称 |
| --- | --- | --- |
| Google | [Google Cloud](https://console.cloud.google.com/auth/clients) 建立桌面应用 OAuth 客户端，配置同意屏幕与测试用户，启用 Gmail 服务 | `OWL_GOOGLE_CLIENT_ID` 与下载的桌面配置中的 `OWL_GOOGLE_CLIENT_SECRET` |
| Microsoft | [Microsoft Entra](https://entra.microsoft.com/) 注册支持个人 Microsoft 账户与组织目录的应用，添加「移动和桌面应用程序」平台，注册 `http://localhost`，使用公共客户端 | `OWL_MICROSOFT_CLIENT_ID`，填写应用程序 ID，无需客户端密钥 |

- Google 授权申请 `https://mail.google.com/`，使用 `http://127.0.0.1:<临时端口>/` 回调。正式分发前按 [Google 桌面授权说明](https://developers.google.com/identity/protocols/oauth2/native-app) 和 [Gmail XOAUTH2 要求](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol) 完成适用的受限范围审核。测试用户和测试阶段令牌可能受限。
- Microsoft 添加 Office 365 Exchange Online 的委托权限 `IMAP.AccessAsUser.All` 和 `SMTP.Send`，请求 `offline_access`。浏览器登录使用所选目录的授权端点和 `http://localhost:<临时端口>/` 接收授权。参见 [Exchange OAuth 文档](https://learn.microsoft.com/en-us/exchange/client-developer/legacy-protocols/how-to-authenticate-an-imap-pop-smtp-application-by-using-oauth) 与 [重定向规则](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url)。组织策略或邮箱设置关闭 IMAP 或 SMTP AUTH 时，管理员仍需允许相应协议。
- 本机构建前设置上述同名环境变量。运行时也可设置，运行时环境优先。官方主分支的发版候选构建从仓库变量读取两个客户端 ID，从同名 Actions Secret 读取 Google 桌面参数，仅传给正式编译步骤。普通提交、PR、手动验收和标签发布步骤不读取官方 OAuth 参数，自编译时可使用自己的应用配置。只使用面向分发的桌面应用凭据，打包进客户端的值可被提取。切勿使用 Web 服务的机密密钥或将任何凭据提交到仓库。普通构建未提供 ID 时保留手动入口。正式候选必须通过 `scripts/compile_release.py --official` 的 Microsoft 应用编号检查，轮换应用时同步更新仓库变量和脚本中的 SHA-256 摘要。
- 本机调试可用 `git config --local owl.microsoftClientId <应用程序ID>` 后执行 `python3 scripts/dev.py`。只有此开发脚本在非 CI 且未显式设置环境变量时读取本地配置，不影响独立检出和正式构建。
- 验收时分别验证同意、拒绝、超时、选错邮箱、重启后同步、令牌过期刷新和撤销授权。IMAP 同步成功不保证 SMTP 已开启，投递需要另行使用有授权的测试账号验证。

## 设计参考与协议范围

服务商和主机的映射参考 [Thunderbird 的 OAuth 服务商设计](https://source-docs.thunderbird.net/en/latest/backend/oauth.html)。应用和租户分开配置的交互参考 [Evolution 的 Microsoft 365 配置说明](https://wiki.gnome.org/Apps/Evolution/EWS/OAuth2)。Owl 沿用 IMAP 和 SMTP 的 XOAUTH2 认证，不使用其他客户端的应用标识，也不要求 EWS 权限。

## 令牌与本地存储

浏览器登录使用系统浏览器、授权码、PKCE S256 和一次性 state，监听本机回环地址。只允许预设收发服务器使用授权令牌。首次 IMAP 登录和收件箱验证通过后，授权所用的客户端参数和刷新令牌一起写入本机加密凭据库，邮件数据库保存带类型的随机编号。访问令牌在内存中短暂缓存。同步、联动和投递按邮箱复用有效令牌，到期时使用刷新令牌，供应商如返回新刷新令牌则同步更新本机凭据。

清除本机登录凭据、移除邮箱、修改邮箱地址或服务器后保存会解除原凭据关联。更换授权成功后清理旧凭据。切换、停用或清理缓存不撤销授权。要结束服务商侧的授权，请在对应账号的安全设置中撤销 Owl 的访问。登录失效时进入该邮箱的「编辑」重新授权。
