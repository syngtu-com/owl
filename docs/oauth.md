# Owl 邮箱授权登录

## 用户操作

进入「设置 → 邮箱管理 → 添加邮箱」。已预设应用身份时，点击 Gmail、Outlook.com 或 Microsoft 365 即可在系统浏览器登录。也可以先输入地址。填写地址后请在浏览器选择同一个账号。检查权限后确认，回到 Owl 等待验证。可在五分钟内重新打开授权页或取消登录。

本版未预设官方应用。Gmail 可选应用专用密码，或点「配置 Google 授权 → 应用配置」填写自己的桌面客户端 ID 与桌面密钥。Microsoft 用户在「应用配置」填写 Entra 应用 ID。仅保存配置不会发起登录，也不会保存临时应用参数。

地址留空时，Google 使用已有 Gmail 权限查询当前账户地址。Microsoft 首次快速添加会请求 `openid email profile` 作为地址提示。缺少提示时需要填写实际地址，别名无法验证时请填写正确邮箱重新登录。提示本身不授予访问权，只有 IMAP 身份验证和只读打开收件箱成功后才保存新授权。首次邮件下载在后台完成。重复地址须确认更新，邮箱管理中的「重新登录」可复用原桌面应用配置。

## 为发行版本配置应用

| 服务 | 注册要求 | 配置名称 |
| --- | --- | --- |
| Google | [Google Cloud](https://console.cloud.google.com/auth/clients) 建立桌面应用 OAuth 客户端，配置同意屏幕与测试用户，启用 Gmail 服务 | `OWL_GOOGLE_CLIENT_ID` 与下载的桌面配置中的 `OWL_GOOGLE_CLIENT_SECRET` |
| Microsoft | [Microsoft Entra](https://entra.microsoft.com/) 注册支持个人 Microsoft 账户与组织目录的应用，添加「移动和桌面应用程序」平台，注册 `http://localhost`，使用公共客户端 | `OWL_MICROSOFT_CLIENT_ID`，填写应用程序 ID，无需客户端密钥 |

- Google 授权申请 `https://mail.google.com/`，使用 `http://127.0.0.1:<临时端口>/` 回调。正式分发前按 [Google 桌面授权说明](https://developers.google.com/identity/protocols/oauth2/native-app) 和 [Gmail XOAUTH2 要求](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol) 完成适用的受限范围审核。测试用户和测试阶段令牌可能受限。
- Microsoft 添加 Office 365 Exchange Online 的委托权限 `IMAP.AccessAsUser.All` 和 `SMTP.Send`，请求 `offline_access`。Owl 通过 common 登录端点和 `http://localhost:<临时端口>/` 接收授权。参见 [Exchange OAuth 文档](https://learn.microsoft.com/en-us/exchange/client-developer/legacy-protocols/how-to-authenticate-an-imap-pop-smtp-application-by-using-oauth) 与 [重定向规则](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url)。组织策略或邮箱设置关闭 IMAP 或 SMTP AUTH 时，管理员仍需允许相应协议。
- 本机构建前设置上述同名环境变量。运行时也可设置，运行时环境优先。官方主分支的发版候选构建从仓库变量读取两个客户端 ID，从同名 Actions Secret 读取 Google 桌面参数，仅传给正式编译步骤。普通提交、PR、手动验收和标签发布步骤不读取官方 OAuth 参数，自编译时可使用自己的应用配置。只使用面向分发的桌面应用凭据，打包进客户端的值可被提取。切勿使用 Web 服务的机密密钥或将任何凭据提交到仓库。配置缺失时构建仍可完成。
- 验收时分别验证同意、拒绝、超时、选错邮箱、重启后同步、令牌过期刷新和撤销授权。IMAP 同步成功不保证 SMTP 已开启，投递需要另行使用有授权的测试账号验证。

## 令牌与本地存储

Owl 使用系统浏览器、授权码、PKCE S256 和一次性 state，监听本机回环地址。只允许预设收发服务器使用授权令牌。首次 IMAP 登录和收件箱验证通过后，授权所用的客户端参数和刷新令牌一起写入本机加密凭据库，邮件数据库保存带类型的随机编号。访问令牌在内存中短暂缓存。同步、联动和投递按邮箱复用有效令牌，到期时使用刷新令牌，供应商如返回新刷新令牌则同步更新本机凭据。

清除本机登录凭据、移除邮箱、修改邮箱地址或服务器后保存会解除原凭据关联。更换授权成功后清理旧凭据。切换、停用或清理缓存不撤销授权。要结束服务商侧的授权，请在对应账号的安全设置中撤销 Owl 的访问。登录失效时进入该邮箱的「编辑」重新授权。
