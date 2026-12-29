<p align="center">
  <img src="../../assets/owl.png" width="92" height="92" alt="Owl">
</p>

<h1 align="center">Owl · Email Harness</h1>

<p align="center"><strong>All your inboxes in one place. Switch between English and Simplified Chinese.</strong><br>Local-first desktop email · macOS Apple Silicon / Windows x64</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/github/v/release/syngtu-com/owl?style=flat-square&amp;logo=github&amp;labelColor=253447&amp;color=246B60" alt="Release"></a>
  <a href="https://github.com/syngtu-com/owl/releases"><img src="https://img.shields.io/github/downloads/syngtu-com/owl/total?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Downloads"></a>
  <a href="https://github.com/syngtu-com/owl/stargazers"><img src="https://img.shields.io/github/stars/syngtu-com/owl?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Stars"></a>
  <a href="https://github.com/syngtu-com/owl/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/syngtu-com/owl/build.yml?branch=main&amp;label=CI&amp;style=flat-square&amp;logo=githubactions&amp;logoColor=white&amp;labelColor=253447" alt="CI"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/license-PolyForm-246B60?style=flat-square&amp;labelColor=253447" alt="PolyForm Noncommercial / Internal Use"></a>
</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/badge/Download-246B60?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Releases"></a>
  <a href="https://www.syngtu.com"><img src="https://img.shields.io/badge/Website-253447?style=for-the-badge&amp;logo=homepage&amp;logoColor=white" alt="Website"></a>
  <a href="../../docs/user-guide.md"><img src="https://img.shields.io/badge/Docs-253447?style=for-the-badge&amp;logo=readthedocs&amp;logoColor=white" alt="User guide (中文)"></a>
  <a href="https://github.com/syngtu-com/owl/issues"><img src="https://img.shields.io/badge/Issues-253447?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="Issues"></a>
</p>

<p align="center">Read this introduction in<br>
  <a href="../../README.md"><img src="https://img.shields.io/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-253447?style=flat" alt="简体中文" height="24"></a>
  <img src="https://img.shields.io/badge/%E2%9C%93%20English-246B60?style=flat" alt="✓ English" height="24">
  <a href="../../docs/readme/zh-Hant.md"><img src="https://img.shields.io/badge/%E7%B9%81%E9%AB%94%E4%B8%AD%E6%96%87-253447?style=flat" alt="繁體中文" height="24"></a>
  <a href="../../docs/readme/ja.md"><img src="https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-253447?style=flat" alt="日本語" height="24"></a>
  <a href="../../docs/readme/ko.md"><img src="https://img.shields.io/badge/%ED%95%9C%EA%B5%AD%EC%96%B4-253447?style=flat" alt="한국어" height="24"></a>
</p>

“Please approve the cover by Friday.” Enable [task extraction](../user-guide.md#新邮件处理) for your work inbox alone. AI suggests a task, an owner and a deadline. Reminders start only after you confirm. Click the envelope beside the task to reopen the message.

Set [permissions for each inbox](../ai-permissions.md), choose which actions need approval and review the activity log. AI and automation are off by default. Sending and receiving mail requires no AI model.

**Use Owl in English or Simplified Chinese.** Choose English under **设置 → 外观 → 界面语言** (Settings → Appearance → Language). The main window, assistant and tray menu switch together. Search the settings guide offline in either language.

Keep the interface in English while [reading a message alongside its translation](../ai-results.md). You can choose a target language for each manual translation. Switching the interface leaves messages, drafts and saved translations untouched and makes no AI requests.

> These examples use Owl v2.0.0 in its dark theme with fictional mail. Check [Releases](https://github.com/syngtu-com/owl/releases/latest) for the available version. [v1 source](https://github.com/syngtu-com/owl/tree/v1) · [Architecture](../architecture.md#运行时架构)

![Owl’s unified inbox, with accounts on the left and the selected message on the right](../screenshots/v2/inbox.png)

Owl combines work and personal accounts in a three-pane inbox. Select one address or check several to filter the list. Replies use the receiving account. Search downloaded messages and attachments offline, save drafts on your computer and choose from five themes or follow the system appearance. In Appearance settings, you can also preview and save a custom accent and background colors for all three panes.

## From a message to a decision

Sort mail by quadrant or put unread messages first. Use **+** to create a task. An envelope on the task takes you back to the original message.

![Mail by priority](../screenshots/v2/matrix.png)

Pick the messages to share with the assistant. Review the proposed reply and move it to a draft. You decide when to send it.

![A draft reply alongside the original email](../screenshots/v2/assistant.png)

Set the account scope for each automation rule. Review suspicious messages in Security Center before releasing restricted content. Follow a report back to its source messages.

<details>
<summary>Automation by account · Reviewing risky attachments and links · Weekly report and source messages · Appearance and list density</summary>

![Automation by account](../screenshots/v2/automation.png)

![Reviewing risky attachments and links](../screenshots/v2/security.png)

![Weekly report and source messages](../screenshots/v2/reports.png)

![Appearance and list density](../screenshots/v2/appearance.png)

</details>

## Install and update

Get a build from [GitHub Releases](https://github.com/syngtu-com/owl/releases). Check its SHA-256 against the matching `.sha256` file or `SHA256SUMS.txt`. Older releases may offer only ZIP files.

| System | Installation |
| --- | --- |
| macOS 13+ on Apple Silicon | Open the DMG and drag Owl into Applications, or extract the ZIP and move Owl.app there. |
| Windows x64 | Run the setup EXE. For portable use, extract the entire ZIP and keep the runtime libraries next to Owl.exe. |

The current Mac build lacks Developer ID signing and notarization. macOS may block it. Check the source and [installation notes](../distribution.md) before proceeding.

**Installation and updates**  Verify the SHA-256 checksum, save your work and back up both your original and active data folders before updating. On macOS 13+ (Apple Silicon), quit Owl, open the DMG and drag Owl to Applications. This build is not signed with Developer ID or notarized. Check the source before opening it. On Windows x64, run the setup EXE. If Owl is running, allow setup to request a normal exit. If it cannot close, finish pending work, quit from the tray and retry. Launch Owl from the Start menu. For a portable copy, extract the entire ZIP and keep the runtime files together. Do not run both copies at once.

**Mail connections**  In Settings → Proxy Settings (设置 → 代理设置), choose the system proxy, HTTP CONNECT or SOCKS5 and select individual mailboxes. VPN routing is managed by your operating system. Browser sign-in follows the browser’s own settings.

**Notifications**  New unread mail alerts, due task reminders, unread badges and background operation are on by default. Turn each off individually in Settings → Notification Management (设置 → 通知管理). Updates preserve saved preferences. Reopen the window from the system tray or menu bar. Use the test button to check delivery. Manage banners, sound and lock screen visibility in system settings. Mail notifications show a count and task alerts omit the title. In-app reminders still work when system alerts are off. Quitting Owl stops synchronization and reminders.

Release builds check for stable updates shortly after launch and every 12 hours. Open **设置 → 关于 Owl** to check manually or turn off automatic checks. Download and installation each require your confirmation. Back up local data before installing. Portable Windows copies open the setup wizard.

## Read, reply and follow up

1. Open **Settings → Accounts → Add account**. Choose a provider or enter IMAP and SMTP details. Official builds include Microsoft sign-in. Choose **Outlook / Hotmail** for personal accounts or **Microsoft 365** for work and school accounts. See [OAuth setup](../oauth.md) for Gmail and custom apps.
2. Select **Add account**. Smart sync listens for new inbox mail with IMAP IDLE when available. Full checks cover the latest 50 messages in each recognized folder, including Junk and Sent. For each account, you can also enable read-only sync for Archive, Trash and up to 8 custom folders. Server-side changes require separate permission.
3. Write in rich text or Markdown, preview the result and save reusable signatures. Turn a message into a task and return to the original from the priority board.

![Composing a reply with an attachment](../screenshots/v2/compose.png)
![Tasks grouped by urgency and importance](../screenshots/v2/tasks.png)

The screenshots use fictional mail. The full guide is in Simplified Chinese. AI and automation are off by default. A model is optional. External providers receive the content you authorize and may charge for requests. Credentials use an encrypted vault. The SQLite database containing messages, attachments and conversations is **not encrypted**.

## Build and license

Use [Rust 1.101.0](../../rust-toolchain.toml), Node.js 24 + npm, Python 3.9+ and Xcode command line tools or MSVC x64 with the Windows SDK + WebView2 Runtime. Run `cargo fetch --locked` and `python3 scripts/dev.py` in the repository root. On Windows use `python` in a developer shell. The development profile has separate storage. Run `python3 scripts/test.py` to test and `python3 scripts/build.py` for local packages. To build the DMG, [install the Finder layout tools](../distribution.md#macos-镜像构建) first. Building the Windows installer also requires Inno Setup 6.3+ (6.x).

Choose either PolyForm Noncommercial or PolyForm Internal Use under the [license](../../LICENSE). Internal Use does not grant redistribution rights. See [commercial licensing](../../COMMERCIAL.md), [third-party notices](../../NOTICE) and [contribution guidelines](../../CONTRIBUTING.md).
