<p align="center">
  <img src="../../assets/owl.png" width="92" height="92" alt="Owl">
</p>

<h1 align="center">Owl · Email Harness</h1>

<p align="center"><strong>여러 계정의 메일을 한곳에서 관리하고 화면 언어를 영어와 중국어 간체로 전환하세요.</strong><br>메일을 기기에 저장하는 데스크톱 메일 앱 · macOS Apple Silicon / Windows x64</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/github/v/release/syngtu-com/owl?style=flat-square&amp;logo=github&amp;labelColor=253447&amp;color=246B60" alt="Release"></a>
  <a href="https://github.com/syngtu-com/owl/releases"><img src="https://img.shields.io/github/downloads/syngtu-com/owl/total?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Downloads"></a>
  <a href="https://github.com/syngtu-com/owl/stargazers"><img src="https://img.shields.io/github/stars/syngtu-com/owl?style=flat-square&amp;labelColor=253447&amp;color=246B60" alt="Stars"></a>
  <a href="https://github.com/syngtu-com/owl/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/syngtu-com/owl/build.yml?branch=main&amp;label=CI&amp;style=flat-square&amp;logo=githubactions&amp;logoColor=white&amp;labelColor=253447" alt="CI"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/license-PolyForm-246B60?style=flat-square&amp;labelColor=253447" alt="PolyForm Noncommercial / Internal Use"></a>
</p>

<p align="center">
  <a href="https://github.com/syngtu-com/owl/releases/latest"><img src="https://img.shields.io/badge/Download-246B60?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="다운로드"></a>
  <a href="https://www.syngtu.com"><img src="https://img.shields.io/badge/Website-253447?style=for-the-badge&amp;logo=homepage&amp;logoColor=white" alt="웹사이트"></a>
  <a href="../../docs/user-guide.md"><img src="https://img.shields.io/badge/Docs-253447?style=for-the-badge&amp;logo=readthedocs&amp;logoColor=white" alt="사용 설명서 (중국어)"></a>
  <a href="https://github.com/syngtu-com/owl/issues"><img src="https://img.shields.io/badge/Issues-253447?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="문제 신고"></a>
</p>

<p align="center">제품 소개 언어<br>
  <a href="../../README.md"><img src="https://img.shields.io/badge/%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-253447?style=flat" alt="简体中文" height="24"></a>
  <a href="../../docs/readme/en.md"><img src="https://img.shields.io/badge/English-253447?style=flat" alt="English" height="24"></a>
  <a href="../../docs/readme/zh-Hant.md"><img src="https://img.shields.io/badge/%E7%B9%81%E9%AB%94%E4%B8%AD%E6%96%87-253447?style=flat" alt="繁體中文" height="24"></a>
  <a href="../../docs/readme/ja.md"><img src="https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-253447?style=flat" alt="日本語" height="24"></a>
  <img src="https://img.shields.io/badge/%E2%9C%93%20%ED%95%9C%EA%B5%AD%EC%96%B4-246B60?style=flat" alt="✓ 한국어" height="24">
</p>

“금요일까지 표지를 확인해 주세요.” 업무용 계정에서만 [할 일 자동 추출](../user-guide.md#新邮件处理)을 켜면 AI가 할 일과 담당자, 마감일을 제안합니다. 직접 확인한 뒤에만 알림이 활성화됩니다. 할 일 옆의 봉투를 클릭하면 원본 메일로 돌아갑니다.

[계정별로 읽기 권한을 설정](../ai-permissions.md)하고 승인이 필요한 작업을 지정하거나 실행 기록을 확인할 수 있습니다. AI와 자동화는 기본적으로 꺼져 있습니다. 메일을 주고받는 데 AI 모델은 필요하지 않습니다.

**화면 언어는 영어와 중국어 간체를 지원합니다.** ‘设置 → 外观 → 界面语言’(Settings → Appearance → Language)에서 언어를 선택하면 기본 창, 별도 AI 도우미 창, 트레이 메뉴가 함께 바뀝니다. 두 언어 모두 오프라인으로 설정 가이드를 검색할 수 있습니다.

직접 번역할 때는 화면 언어와 별도로 번역 언어를 선택하고 [원문과 번역문을 단락별로 비교](../ai-results.md)할 수 있습니다. 화면 언어를 바꿔도 원본 메일, 임시 저장한 메일, 기존 번역은 그대로 유지되며 AI 모델을 다시 호출하지 않습니다.

> 아래 화면은 Owl v2.0.0의 어두운 테마와 가상 메일을 사용합니다. 다운로드 가능한 버전은 [릴리스](https://github.com/syngtu-com/owl/releases/latest)에서 확인하세요. [v1 브랜치](https://github.com/syngtu-com/owl/tree/v1) · [구조도](../architecture.md#运行时架构)

![Owl 통합 받은편지함](../screenshots/v2/inbox.png)

세 개의 열에서 업무용 메일과 개인 메일을 함께 확인하세요. 주소를 클릭하면 해당 계정만 보이고, 여러 계정을 체크하면 메일을 모아서 볼 수 있습니다. 답장할 때는 메일을 받은 계정이 자동으로 선택됩니다. 내려받은 메일은 오프라인에서 검색할 수 있고 초안은 기기에 저장됩니다. 다섯 가지 테마 중 하나를 고르거나 시스템 설정을 따를 수 있습니다. 화면 설정에서 강조색과 세 열의 배경색을 직접 선택하고 미리 본 뒤 저장할 수도 있습니다.

## 메일을 확인하고 답장하기까지

중요도와 긴급도로 메일을 분류하거나 읽지 않은 메일부터 보세요. ＋ 버튼으로 할 일을 만들고 봉투 아이콘을 눌러 원문으로 돌아갈 수 있습니다.

![메일 우선순위](../screenshots/v2/matrix.png)

AI 도우미와 공유할 메일을 고르고 답변을 확인한 뒤 답장 초안에 넣으세요. 보내는 시점은 직접 결정합니다.

![원문과 AI 답장 제안](../screenshots/v2/assistant.png)

자동화 규칙마다 계정을 지정하세요. 보안 센터에서 차단 이유를 확인하고 제한 해제 여부를 결정할 수 있습니다. 주간 보고서에서 출처 메일을 다시 열어보세요.

<details>
<summary>계정별 자동화 · 첨부 파일과 링크 위험 검토 · 주간 보고서와 출처 · 테마와 목록 밀도</summary>

![계정별 자동화](../screenshots/v2/automation.png)

![첨부 파일과 링크 위험 검토](../screenshots/v2/security.png)

![주간 보고서와 출처](../screenshots/v2/reports.png)

![테마와 목록 밀도](../screenshots/v2/appearance.png)

</details>

## 설치와 업데이트

[GitHub Releases](https://github.com/syngtu-com/owl/releases)에서 파일을 받은 뒤 같은 이름의 `.sha256` 또는 `SHA256SUMS.txt`와 대조하세요. 이전 버전은 ZIP만 제공할 수 있습니다.

| 운영 체제 | 설치 방법 |
| --- | --- |
| macOS 13 이상, Apple Silicon | DMG를 열어 Owl을 응용 프로그램 폴더로 드래그하세요. ZIP은 압축을 푼 뒤 Owl.app을 옮기세요. |
| Windows x64 | setup.exe를 실행하세요. 포터블 버전은 ZIP 전체를 풀고 DLL 파일을 그대로 둔 채 Owl.exe를 실행하세요. |

Mac 버전은 아직 Apple Developer ID 서명과 공증을 받지 않아 실행이 차단될 수 있습니다. 배포 출처와 [설치 안내](../distribution.md)를 확인하세요.

정식 버전은 실행 직후와 이후 12시간마다 안정 버전을 확인합니다. ‘设置 → 关于 Owl’에서 직접 확인하거나 자동 확인을 끌 수 있습니다. 다운로드와 설치는 각각 확인을 거칩니다. 설치 전에 데이터를 백업하세요. Windows 포터블 버전은 설치 마법사를 엽니다.

## 메일에서 할 일까지

1. ‘设置 → 邮箱管理 → 添加邮箱’에서 제공업체를 선택하거나 IMAP과 SMTP를 입력하세요. 공식 버전은 Microsoft 로그인을 기본으로 지원합니다. 개인 계정은 ‘Outlook / Hotmail’, 회사 또는 학교 계정은 ‘Microsoft 365’를 선택하세요. Gmail 및 사용자 지정 앱은 [OAuth 안내](../oauth.md)를 참고하세요.
2. ‘添加邮箱’를 선택하세요. 기본적으로 받은편지함의 새 메일을 실시간으로 확인합니다. 전체 점검 시에는 인식된 스팸함과 보낸편지함을 포함해 폴더마다 최근 50통을 확인합니다. 계정별로 보관함, 휴지통과 최대 8개의 사용자 지정 폴더를 읽기 전용으로 동기화할 수 있습니다. 서버에 변경 사항을 반영하려면 별도로 허용해야 합니다.
3. 서식 있는 텍스트나 Markdown으로 답장을 쓰고 미리 보세요. 메일로 할 일을 만들면 중요도와 긴급도에 따라 정리한 보드에서 원문으로 돌아갈 수 있습니다.

![답장 작성](../screenshots/v2/compose.png)
![네 영역에 분류한 할 일](../screenshots/v2/tasks.png)

화면에는 가상 메일을 사용했습니다. 상세 설명서는 중국어 간체로 제공됩니다. AI와 자동화는 기본적으로 꺼져 있습니다. 외부 모델을 사용하면 허용한 내용이 제공업체로 전송되며 비용이 발생할 수 있습니다. 인증 정보는 암호화하지만 메일, 첨부 파일과 대화를 저장하는 SQLite 데이터베이스는 **암호화하지 않습니다**.

## 빌드와 라이선스

[Rust 1.101.0](../../rust-toolchain.toml), Node.js 24 + npm, Python 3.9 이상, Xcode 명령줄 도구 또는 MSVC x64와 Windows SDK + WebView2 Runtime가 필요합니다. 저장소 루트에서 `cargo fetch --locked`와 `python3 scripts/dev.py`를 차례로 실행하세요. Windows 개발자 셸에서는 `python`을 사용하세요. 개발 버전의 데이터는 별도로 저장됩니다. 테스트는 `python3 scripts/test.py`, 패키지 생성은 `python3 scripts/build.py`로 실행합니다. DMG를 만들기 전에 [Finder 레이아웃 도구](../distribution.md#macos-镜像构建)를 설치하세요. Windows 설치 프로그램을 만들려면 Inno Setup 6.3 이상의 6.x 버전이 필요합니다.

[PolyForm Noncommercial 또는 Internal Use](../../LICENSE) 중 하나를 선택하세요. Internal Use는 재배포 권한을 부여하지 않습니다. [상업용 라이선스](../../COMMERCIAL.md), [제3자 고지](../../NOTICE), [기여 안내](../../CONTRIBUTING.md)도 참고하세요.
