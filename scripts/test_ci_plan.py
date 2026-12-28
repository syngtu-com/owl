"""用合成事件检查分级、整批差异和发版隔离。

@author Andersen
"""
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

import ci_plan


class ValidationPlanTests(unittest.TestCase):
    """检查轻量路径白名单及混合变更的升级规则。"""

    def test_levels(self):
        """未知文件和安装包内的说明不能只做文档检查。"""
        cases = [
            ('docs', ['README.md', 'docs/readme/en.md', 'docs/screenshots/v2/inbox.png']),
            ('docs', ['docs/architecture.md', 'CONTRIBUTING.md']),
            ('frontend', ['README.md', 'frontend/src/features/mail/Reader.vue']),
            ('frontend', ['frontend/src/shared/ui/a.css', 'frontend/tests/window.mjs']),
            ('desktop', ['frontend/package-lock.json']),
            ('desktop', ['frontend/src/features/mail/unknown.rs']),
            ('desktop', ['docs/other.py']),
            ('desktop', ['README.md', 'docs/screenshots/v2/inbox.png', 'docs/user-guide.md',
                      'scripts/check.py', 'scripts/test_public_files.py']),
            ('desktop', ['scripts/test_candidate.py', 'docs/user-guide.md']),
            ('desktop', ['crates/owl-mail/src/lib.rs', 'frontend/src/layouts/shell.css']),
            ('workflow', ['.github/workflows/build.yml', 'README.md']),
            ('workflow', ['scripts/ci_plan.py', 'frontend/tests/window.mjs']),
            ('acceptance', ['.github/workflows/build.yml', 'scripts/installers.py']),
            ('desktop', []),
            ('acceptance', ['DISTRIBUTION.md']),
            ('acceptance', ['frontend/src/platform/commands.ts']),
            ('acceptance', ['scripts/owl.iss', 'docs/distribution.md']),
            ('acceptance', ['crates/owl-sandbox/src/lib.rs', 'Cargo.toml']),
            ('acceptance', ['crates/owl-storage/src/lib.rs', 'scripts/release.py']),
        ]
        for expected, paths in cases:
            with self.subTest(paths=paths):
                self.assertEqual(ci_plan.classify(paths), expected)
                self.assertEqual(ci_plan.classify(paths[::-1]), expected)

    @patch('ci_plan.subprocess.check_output', return_value=b'scripts/check.py\0README.md\0')
    @patch('ci_plan.subprocess.run')
    def test_screenshot_allowlist(self, check, diff):
        """仅路径行变化允许走文档验证。校验逻辑变化或差异命令异常时回到双平台。"""
        event = dict(before='a' * 40, after='b' * 40)
        for code in (0, 1, 128):
            check.return_value.returncode = code
            self.assertEqual(ci_plan.scope('push', event, event['after'], ''),
                             'desktop' if code else 'docs')

    @patch('ci_plan.subprocess.check_output')
    def test_push_and_pr(self, diff):
        """整批提交、跨目录移动、换行文件名和误标分类。"""
        base, head, merge = 'a' * 40, 'b' * 40, 'c' * 40
        payload = dict(before=base, after=head, head_commit=dict(message='v2.0.0 [DOC]'))
        diff.return_value = b'docs/a\nb.md\0README.md\0'
        self.assertEqual(ci_plan.scope('push', payload, head, ''), 'docs')
        command = diff.call_args.args[0]
        self.assertIn(base + '..' + head, command)
        self.assertIn('--no-renames', command)
        self.assertIn('-z', command)
        diff.return_value = b'crates/owl-core/src/lib.rs\0docs/design-system.md\0'
        self.assertEqual(ci_plan.scope('push', payload, head, ''), 'desktop')
        pr = dict(pull_request=dict(base=dict(sha=base), head=dict(sha=head)))
        diff.return_value = b'frontend/src/features/mail/Reader.vue\0'
        self.assertEqual(ci_plan.scope('pull_request', pr, merge, ''), 'frontend')
        self.assertIn(base + '...' + head, diff.call_args.args[0])

    @patch('ci_plan.subprocess.check_output')
    def test_manual_candidate_and_incomplete_history(self, diff):
        """手动和缺少历史时执行安装验收，正式候选始终跑全套。"""
        head = 'a' * 40
        self.assertEqual(ci_plan.scope('push', {}, head, 'v2.0.0'), 'candidate')
        for event, payload in [('workflow_dispatch', {}), ('pull_request', {}),
                               ('push', dict(before='0' * 40, after=head)),
                               ('push', dict(before='--help', after=head)),
                               ('push', dict(before='b' * 40, after=head, forced=True))]:
            self.assertEqual(ci_plan.scope(event, payload, head, ''), 'acceptance')
        diff.assert_not_called()
        diff.side_effect = [subprocess.CalledProcessError(128, 'git'), b'docs/\xff.md\0']
        for _ in range(2):
            self.assertEqual(ci_plan.scope('push', dict(before='b' * 40, after=head), head, ''),
                             'acceptance')

    def test_workflow_gates(self):
        """文档不占用桌面运行器，手动验收不汇总为正式产物。"""
        workflows = Path(__file__).resolve().parents[1] / '.github/workflows'
        build = (workflows / 'build.yml').read_text(encoding='utf-8')
        release = (workflows / 'release.yml').read_text(encoding='utf-8')
        plan, rest = build.split('\n  frontend:\n')
        ui, rest = rest.split('\n  build:\n')
        desktop, candidate = rest.split('\n  candidate:\n')
        self.assertIn('test_public_files', plan)
        self.assertIn('steps.plan.outputs.level', plan)
        self.assertIn("if: needs.plan.outputs.level == 'frontend' || needs.plan.outputs.level == 'workflow'", ui)
        self.assertIn('ubuntu-24.04', ui)
        self.assertIn('npm test', ui)
        self.assertNotIn('secrets.', plan + ui)
        self.assertIn("if: needs.plan.outputs.level != 'docs' && needs.plan.outputs.level != 'frontend'", desktop)
        self.assertIn("if: needs.plan.outputs.level == 'acceptance' && needs.plan.outputs.tag == ''", desktop)
        self.assertIn("if: needs.plan.outputs.tag != ''", candidate)
        self.assertIn("tags: ['v*']", release)
        self.assertNotIn('workflow_dispatch:', release)
        for workflow in [build, release]:
            self.assertIn('run-name:', workflow)
