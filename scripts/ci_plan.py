"""只用本地 Git 对象决定验收范围。发版权限仍由 candidate.py 单独决定。

@author Andersen
"""
import re
import subprocess

from release import ROOT

# 图片白名单与公开文件测试随文档运行，其他脚本保留双平台校验。
DOC_FILES = {'README.md', 'CONTRIBUTING.md', 'CLA.md', 'scripts/test_public_files.py'}
# 安装器、沙箱、存储和系统集成改动需要额外的安装升级验收。
NATIVE = (
    'migrations/', 'crates/owl-tauri/', 'crates/owl-sandbox/', 'crates/owl-platform/', 'crates/owl-desktop/',
    'crates/owl-updater/', 'crates/owl-runtime/', 'vendor/gpui_platform_macos/',
    'crates/owl-storage/', 'assets/windows/', 'frontend/src/platform/',
)
# 直接影响程序包、安装流程和原生窗口的单文件入口。
PACKAGING = {
    'scripts/upgrade_plan.py', 'scripts/compatibility.py', 'scripts/installers.py', 'scripts/check_setup.py',
    'scripts/check_shortcut.ps1', 'scripts/owl.iss', 'scripts/package_macos.py',
    'scripts/release.py', 'scripts/compile_release.py', 'scripts/dmg_background.swift',
    'scripts/requirements-dmg.txt', 'scripts/sandbox_checks.py', 'scripts/sign_macos_ci.py',
    'scripts/build.py', 'scripts/smoke.py', 'scripts/msvc.py', 'DISTRIBUTION.md',
    'crates/owl-mail/src/sandbox.rs', 'src/main.rs', 'frontend/src/main.ts',
    'frontend/src/app/App.vue', 'frontend/src/app/Detached.vue',
    'frontend/src/bridge.ts', 'frontend/src/layouts/TitleBar.vue',
}
# 只允许已知的界面源文件走浏览器检查。锁文件、桥接和未知扩展保留桌面验证。
UI = ('frontend/src/features/', 'frontend/src/shared/', 'frontend/src/layouts/',
      'frontend/gallery/', 'frontend/tests/')
# 名称只供日志展示，禁止使用提交文案控制是否跳过检查。
LABELS = {'docs': '文档验证', 'frontend': '前端验证', 'desktop': '客户端验证',
          'workflow': '客户端验证与 Linux 前端回归',
          'acceptance': '安装升级验收', 'candidate': '正式候选构建',
          'history': '每周升级回归'}


def classify(paths, *, screenshots_only=False):
    """按最高风险合并所有文件。空差异和未知路径至少执行双平台验证。"""
    if not paths:
        return 'desktop'
    # 修改调度器时实际跑一次轻量前端作业，避免该路径长期未经验证。
    workflow = {'.github/workflows/build.yml', 'scripts/ci_plan.py', 'scripts/candidate.py'}
    level = 'docs'
    for path in paths:
        if path in PACKAGING or path.startswith(NATIVE):
            return 'acceptance'
        if (path in DOC_FILES or (path == 'scripts/check.py' and screenshots_only)
                or path.startswith('docs/') and path.endswith('.md')
                or path.startswith('docs/screenshots/') and path.endswith('.png')):
            continue
        if path.startswith(UI) and path.endswith(('.css', '.vue', '.ts', '.mjs')):
            if level == 'docs':
                level = 'frontend'
        else:
            level = 'desktop'
    return 'workflow' if workflow.intersection(paths) else level


def scope(event, payload, pin, tag, root=ROOT):
    """推送比较整批前后快照，PR 从共同祖先比较。缺少历史时保留完整安装验收。"""
    if event == 'schedule':
        return 'history'
    if tag:
        return 'candidate'
    if event == 'push' and not payload.get('forced') and payload.get('after') == pin:
        start, end = payload.get('before'), pin
        separator = '..'
    elif event == 'pull_request':
        pr = payload.get('pull_request') or {}
        start, end = (pr.get('base') or {}).get('sha'), (pr.get('head') or {}).get('sha')
        separator = '...'
    else:
        return 'acceptance'
    if not all(re.fullmatch('[0-9a-f]{40}', sha or '') and sha != '0' * 40 for sha in (start, end)):
        return 'acceptance'
    try:
        # 禁止重命名折叠，跨目录移动必须同时检查旧路径和新路径。文件名允许换行。
        data = subprocess.check_output(
            ['git', 'diff', '--name-only', '-z', '--no-renames', '--no-ext-diff',
             start + separator + end, '--'], cwd=root)
        paths = [p.decode('utf-8') for p in data.split(b'\0') if p]
        # check.py 还负责依赖和许可证校验。只在它仅改动截图路径行时降级。
        images = r"^[[:space:]]*('docs/screenshots/[A-Za-z0-9_./-]+\.png',[[:space:]]*)+$"
        screenshots_only = 'scripts/check.py' in paths and subprocess.run(
            ['git', 'diff', '--quiet', '--no-ext-diff', '-I', images, start + separator + end,
             '--', 'scripts/check.py'], cwd=root).returncode == 0
        return classify(paths, screenshots_only=screenshots_only)
    except (subprocess.CalledProcessError, UnicodeDecodeError):
        print('无法完整读取文件差异，执行双平台安装升级验收')
        return 'acceptance'
