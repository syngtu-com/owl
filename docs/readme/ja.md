<p align="center">
  <img src="../../assets/owl.png" width="92" height="92" alt="Owl">
</p>

<h1 align="center">Owl · Email Harness</h1>

<p align="center"><strong>複数のメールアカウントをひとつの受信トレイで。表示は英語と簡体字中国語に切り替えられます。</strong><br>メールを端末に保存するデスクトップアプリ · macOS Apple Silicon / Windows x64</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/github/v/release/syngtu-com/owl?style=flat-square&amp;logo=github&amp;labelColor=253447&amp;color=246B60" alt="Release"></a>
  <a href="https://github.com/syngtu-com/owl/releases"><img src="https://img.shields.io/github/downloads/syngtu-com/owl/total?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Downloads"></a>
  <a href="https://github.com/syngtu-com/owl/stargazers"><img src="https://img.shields.io/github/stars/syngtu-com/owl?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Stars"></a>
  <a href="https://github.com/syngtu-com/owl/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/syngtu-com/owl/build.yml?branch=main&amp;label=CI&amp;style=flat-square&amp;logo=githubactions&amp;logoColor=white&amp;labelColor=253447" alt="CI"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/license-PolyForm-246B60?style=flat-square&amp;labelColor=253447" alt="PolyForm Noncommercial / Internal Use"></a>
</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/badge/Download-246B60?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="ダウンロード"></a>
  <a href="https://www.syngtu.com"><img src="https://img.shields.io/badge/Website-253447?style=for-the-badge&amp;logo=homepage&amp;logoColor=white" alt="公式サイト"></a>
  <a href="../../docs/user-guide.md"><img src="https://img.shields.io/badge/Docs-253447?style=for-the-badge&amp;logo=readthedocs&amp;logoColor=white" alt="使い方（中国語）"></a>
  <a href="https://github.com/syngtu-com/owl/issues"><img src="https://img.shields.io/badge/Issues-253447?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="問題を報告"></a>
</p>

<p align="center">製品紹介の言語<br>
  <a href="../../README.md"><img src="https://img.shields.io/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-253447?style=flat" alt="简体中文" height="24"></a>
  <a href="../../docs/readme/en.md"><img src="https://img.shields.io/badge/English-253447?style=flat" alt="English" height="24"></a>
  <a href="../../docs/readme/zh-Hant.md"><img src="https://img.shields.io/badge/%E7%B9%81%E9%AB%94%E4%B8%AD%E6%96%87-253447?style=flat" alt="繁體中文" height="24"></a>
  <img src="https://img.shields.io/badge/%E2%9C%93%20%E6%97%A5%E6%9C%AC%E8%AA%9E-246B60?style=flat" alt="✓ 日本語" height="24">
  <a href="../../docs/readme/ko.md"><img src="https://img.shields.io/badge/%ED%95%9C%EA%B5%AD%EC%96%B4-253447?style=flat" alt="한국어" height="24"></a>
</p>

「金曜日までに表紙の確認をお願いします」というメールが届いたら。仕事用のアカウントだけで[タスクの自動抽出](../user-guide.md#新邮件处理)を有効にすると、AI が作業内容、担当者、期限を提案します。リマインダーは確認後に有効になります。タスク横の封筒をクリックすると元のメールに戻れます。

[アカウントごとに閲覧範囲を設定](../ai-permissions.md)し、承認が必要な操作を選んで、実行履歴を確認できます。AI と自動化は初期設定ではオフです。メールの送受信に AI モデルは不要です。

**表示言語は英語と簡体字中国語の 2 種類です。** 「设置 → 外观 → 界面语言」（Settings → Appearance → Language）で選ぶと、メイン画面、アシスタントの別ウィンドウ、トレイメニューが切り替わります。設定ガイドはどちらの言語でもオフラインで検索できます。

手動翻訳では画面の言語とは別に翻訳先を選び、[原文と訳文を段落ごとに比較](../ai-results.md)できます。表示言語を切り替えても、元のメール、下書き、保存済みの訳文は変わらず、AI へのリクエストも発生しません。

> 掲載画像は Owl v2.0.0 のダークテーマで、架空のメールを使用しています。配布中のバージョンは[リリースページ](https://github.com/syngtu-com/owl/releases/latest)で確認できます。[v1 ブランチ](https://github.com/syngtu-com/owl/tree/v1) · [構成図](../architecture.md#运行时架构)

![Owl の統合受信箱](../screenshots/v2/inbox.png)

仕事と個人のメールを同じ画面で確認できます。アドレスをクリックして 1 つのアカウントに絞り込んだり、複数にチェックを入れてまとめて表示したりできます。返信には受信したアカウントが選ばれます。ダウンロード済みのメールはオフラインでも検索でき、下書きは端末に保存されます。配色は 5 種類から選ぶか、システムに合わせられます。外観設定でアクセントカラーと各ペインの背景色を変更し、プレビューして保存できます。

## 受信から校了まで

重要度と緊急度でメールを分類したり、未読のメールを先に表示したりできます。「＋」でタスクを作成し、封筒アイコンから元のメールに戻れます。

![メールの優先順位](../screenshots/v2/matrix.png)

AI に渡すメールを選び、回答を確認してから返信の下書きに移します。送信は自分で行います。

![原文と返信案](../screenshots/v2/assistant.png)

自動処理の対象アカウントはルールごとに設定できます。セキュリティセンターで制限の理由を確認し、週報からは根拠となったメールを開けます。

<details>
<summary>アカウント別の自動処理 · 添付ファイルとリンクの確認 · 週報と参照元 · 外観と一覧の表示密度</summary>

![アカウント別の自動処理](../screenshots/v2/automation.png)

![添付ファイルとリンクの確認](../screenshots/v2/security.png)

![週報と参照元](../screenshots/v2/reports.png)

![外観と一覧の表示密度](../screenshots/v2/appearance.png)

</details>

## インストールと更新

[GitHub Releases](https://github.com/syngtu-com/owl/releases) からダウンロードし、同名の `.sha256` または `SHA256SUMS.txt` で照合してください。古いバージョンには ZIP しかない場合があります。

| 対応環境 | インストール方法 |
| --- | --- |
| macOS 13 以降、Apple Silicon | DMG を開き、Owl を「アプリケーション」にドラッグします。ZIP の場合は展開して Owl.app を移動します。 |
| Windows x64 | setup.exe を実行します。ポータブル版は ZIP 全体を展開し、DLL を移動せずに Owl.exe を開きます。 |

Mac 版は Apple Developer ID による署名と公証を受けていないため、起動がブロックされる場合があります。配布元と[インストール手順](../distribution.md)をご確認ください。

リリース版は起動後とその後 12 時間ごとに安定版を確認します。「设置 → 关于 Owl」で手動確認や自動確認の停止ができます。ダウンロードとインストールにはそれぞれ確認が必要です。更新前にデータをバックアップしてください。Windows ポータブル版ではインストールウィザードが開きます。

## メールからタスクへ

1. 「设置 → 邮箱管理 → 添加邮箱」でサービスを選ぶか、IMAP と SMTP を入力します。公式版では Microsoft アカウントで直接サインインできます。個人用は「Outlook / Hotmail」、職場や学校用は「Microsoft 365」を選びます。Gmail と独自のアプリについては [OAuth の設定](../oauth.md)をご覧ください。
2. 「添加邮箱」を選びます。通常は受信トレイの新着をリアルタイムで確認します。定期的な同期では、認識できた迷惑メールと送信済みのフォルダーも含め、各フォルダーの最新 50 件を確認します。アカウントごとにアーカイブ、ゴミ箱、最大 8 個のカスタムフォルダーの読み取り専用同期を追加できます。サーバーへの変更の反映には別途許可が必要です。
3. リッチテキストや Markdown で返信し、送信前にプレビューできます。メールからタスクを作成すると、重要度と緊急度で分類したボードから元のメールに戻れます。

![返信の作成](../screenshots/v2/compose.png)
![重要度と緊急度で分類したタスク](../screenshots/v2/tasks.png)

画像のメールは架空のものです。詳しい説明書は簡体字中国語です。AI と自動化は初期状態で無効です。外部モデルには許可した内容が送られ、料金が発生する場合があります。認証情報は暗号化されますが、メール、添付ファイル、会話を保存する SQLite データベースは**暗号化されません**。

## ビルドとライセンス

[Rust 1.101.0](../../rust-toolchain.toml)、Node.js 24 + npm, Python 3.9 以降、Xcode コマンドラインツールまたは MSVC x64 と Windows SDK + WebView2 Runtime を用意します。`cargo fetch --locked`、`python3 scripts/dev.py` の順に実行してください。Windows の開発者シェルでは `python` を使用します。開発版のデータは別に保存されます。テストは `python3 scripts/test.py`、パッケージ作成は `python3 scripts/build.py` です。DMG の作成には [Finder レイアウト用ツール](../distribution.md#macos-镜像构建) が必要です。Windows インストーラーには Inno Setup 6.3 以降の 6.x が必要です。

[PolyForm Noncommercial または Internal Use](../../LICENSE) を選択してください。Internal Use に再配布権は含まれません。[商用利用](../../COMMERCIAL.md)、[第三者の権利](../../NOTICE)、[貢献方法](../../CONTRIBUTING.md)もご確認ください。
