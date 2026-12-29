<p align="center">
  <img src="../../assets/owl.png" width="92" height="92" alt="Owl">
</p>

<h1 align="center">Owl · Email Harness</h1>

<p align="center"><strong>中英文介面隨時切換，多個信箱一起管理。</strong><br>簡體中文 / English · 優先在本機處理郵件的桌面應用程式 · macOS Apple Silicon / Windows x64</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/github/v/release/syngtu-com/owl?style=flat-square&amp;logo=github&amp;labelColor=253447&amp;color=246B60" alt="Release"></a>
  <a href="https://github.com/syngtu-com/owl/releases"><img src="https://img.shields.io/github/downloads/syngtu-com/owl/total?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Downloads"></a>
  <a href="https://github.com/syngtu-com/owl/stargazers"><img src="https://img.shields.io/github/stars/syngtu-com/owl?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Stars"></a>
  <a href="https://github.com/syngtu-com/owl/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/syngtu-com/owl/build.yml?branch=main&amp;label=CI&amp;style=flat-square&amp;logo=githubactions&amp;logoColor=white&amp;labelColor=253447" alt="CI"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/license-PolyForm-246B60?style=flat-square&amp;labelColor=253447" alt="PolyForm Noncommercial / Internal Use"></a>
</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/badge/Download-246B60?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="下載與歷史版本"></a>
  <a href="https://www.syngtu.com"><img src="https://img.shields.io/badge/Website-253447?style=for-the-badge&amp;logo=homepage&amp;logoColor=white" alt="官網"></a>
  <a href="../../docs/user-guide.md"><img src="https://img.shields.io/badge/Docs-253447?style=for-the-badge&amp;logo=readthedocs&amp;logoColor=white" alt="使用手冊"></a>
  <a href="https://github.com/syngtu-com/owl/issues"><img src="https://img.shields.io/badge/Issues-253447?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="回報問題"></a>
</p>

<p align="center">產品介紹<br>
  <a href="../../README.md"><img src="https://img.shields.io/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-253447?style=flat" alt="简体中文" height="24"></a>
  <a href="../../docs/readme/en.md"><img src="https://img.shields.io/badge/English-253447?style=flat" alt="English" height="24"></a>
  <img src="https://img.shields.io/badge/%E2%9C%93%20%E7%B9%81%E9%AB%94%E4%B8%AD%E6%96%87-246B60?style=flat" alt="✓ 繁體中文" height="24">
  <a href="../../docs/readme/ja.md"><img src="https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-253447?style=flat" alt="日本語" height="24"></a>
  <a href="../../docs/readme/ko.md"><img src="https://img.shields.io/badge/%ED%95%9C%EA%B5%AD%EC%96%B4-253447?style=flat" alt="한국어" height="24"></a>
</p>

收到「請在週五前確認封面」的信件？你可以只為工作信箱開啟[自動擷取待辦](../user-guide.md#新邮件处理)。AI 會列出任務、負責人和期限，等你確認後才啟用提醒。點選待辦旁的信封就能回到原信。

你可以[為各信箱設定資料存取權限](../ai-permissions.md)，指定哪些操作需要核准，並查看執行紀錄。AI 與自動化功能預設關閉，日常收發信件無需設定模型。

**介面支援簡體中文和英文。** 在「设置 → 外观 → 界面语言」選擇簡體中文或 English，主視窗、獨立助理和系統匣選單會一起切換。設定指南支援中英文離線搜尋。

手動翻譯時可另選目標語言，[逐段對照原文與譯文](../ai-results.md)。切換介面語言會保留原信、草稿和既有譯文，也不會觸發新的模型請求。

> 以下以 Owl v2.0.0 的夜梟黑主題和虛構郵件示範。可下載的版本請見[發行頁](https://github.com/syngtu-com/owl/releases/latest)。[v1 分支](https://github.com/syngtu-com/owl/tree/v1) · [架構圖](../architecture.md#运行时架构)

![Owl 三欄統一收件匣](../screenshots/v2/inbox.png)

在同一個視窗處理工作和私人信件。點選地址可單獨查看，勾選多個信箱即可合併檢視，回覆時會自動選用收到信件的帳號。已下載的信件可以離線搜尋，草稿留在本機。點右上角調色盤可切換五種配色或跟隨系統。也可以在外觀設定中自訂強調色和三欄背景色，預覽後再儲存。

## 從收到信件到確認交稿

依四象限或未讀狀態排列信件。按「＋」新增待辦，點待辦旁的信封就能返回原信。

![郵件四象限](../screenshots/v2/matrix.png)

選擇要交給 AI 助手的信件，核對建議後放入回覆草稿，由你決定何時寄出。

![在原信旁核對 AI 建議](../screenshots/v2/assistant.png)

每條自動化規則可指定不同信箱。在安全中心查看攔截原因，再決定是否解除限制。週報也能逐封回查來源。

<details>
<summary>依信箱選擇規則 · 安全中心的附件與連結風險 · 週報與來源信件 · 外觀與清單密度</summary>

![依信箱選擇規則](../screenshots/v2/automation.png)

![安全中心的附件與連結風險](../screenshots/v2/security.png)

![週報與來源信件](../screenshots/v2/reports.png)

![外觀與清單密度](../screenshots/v2/appearance.png)

</details>

## 安裝與更新

請從 [GitHub Releases](https://github.com/syngtu-com/owl/releases) 下載，核對同名 `.sha256` 或 `SHA256SUMS.txt`。舊版可能只提供 ZIP。

| 系統 | 安裝方式 |
| --- | --- |
| macOS 13 以上，Apple Silicon | 開啟 DMG，將 Owl 拖到「應用程式」，也可解壓縮 ZIP 後移動 Owl.app。 |
| Windows x64 | 執行 setup.exe。免安裝版請完整解壓縮 ZIP，保留與 Owl.exe 同一目錄下的執行階段程式庫。 |

Mac 版目前尚未使用 Apple Developer ID 簽署及公證，系統可能阻止首次開啟。請核對來源及[安裝說明](../distribution.md)。

正式版啟動後會自動檢查穩定版，之後每 12 小時檢查一次。可在「设置 → 关于 Owl」手動檢查或關閉自動檢查。下載和安裝都需要確認，更新前請備份資料。Windows 免安裝版會開啟安裝精靈。

## 收信、回覆與待辦事項

1. 在「设置 → 邮箱管理 → 添加邮箱」選擇服務商，或手動填寫 IMAP 和 SMTP 設定。正式版內建 Microsoft 登入。個人信箱選「Outlook / Hotmail」，公司或學校信箱選「Microsoft 365」。Gmail 與自訂應用程式請參閱 [OAuth 指南](../oauth.md)。
2. 選擇「添加邮箱」。智慧同步會優先即時接收收件匣的新信。完整檢查也會讀取可辨識的垃圾郵件和寄件備份，每個資料夾各檢查最近 50 封。可依信箱開啟封存、已刪除及最多 8 個自訂資料夾的唯讀同步。要將變更寫回伺服器，須另外授權。
3. 使用圖文編輯器或 Markdown 寫信並預覽版面。將信件轉成待辦事項，按重要性和急迫性分組，隨時從四象限回到原信。

![回覆工作信件](../screenshots/v2/compose.png)
![以四象限整理待辦](../screenshots/v2/tasks.png)

畫面使用虛構信件，詳細手冊為簡體中文。AI 與自動化預設關閉。外部模型服務商會收到您授權的內容，可能產生費用。憑證使用加密儲存庫，信件、附件及對話所在的 SQLite 資料庫**未加密**。

## 建置與授權

請準備 [Rust 1.101.0](../../rust-toolchain.toml)、Node.js 24 + npm, Python 3.9 以上及 Xcode 命令列工具或 MSVC x64 與 Windows SDK + WebView2 Runtime。依序執行 `cargo fetch --locked`、`python3 scripts/dev.py`。Windows 開發者終端機請使用 `python`。開發版資料獨立儲存。測試及打包請執行 `python3 scripts/test.py`、`python3 scripts/build.py`。製作 DMG 前請先[安裝鏡像佈局工具](../distribution.md#macos-镜像构建)。Windows 安裝程式需要 Inno Setup 6.3 以上的 6.x 版本。

請依用途選擇 [PolyForm Noncommercial 或 Internal Use 授權](../../LICENSE)。Internal Use 不授予散布權。另請參閱[商業授權](../../COMMERCIAL.md)、[第三方聲明](../../NOTICE)及[貢獻指南](../../CONTRIBUTING.md)。
