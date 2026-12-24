"""发行体积阈值与归档范围回归测试。

@author Andersen
"""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from dataclasses import replace
import zipfile

import release
import size_budget as budget


class SizeTests(unittest.TestCase):
    """验证不同平台的体积统计口径和预算边界。"""
    def test_thresholds_are_inclusive_and_independent(self):
        """各项指标独立判定，到达阈值即触发。"""
        policy = dict(baseline=dict.fromkeys(budget.LABELS, 100), warn_percent=3, fail_percent=8)
        values = dict(archive=102, installed=103, binary=108)
        rows = budget.evaluate(values, policy)
        self.assertEqual([item['status'] for item in rows.values()], ['ok', 'warning', 'error'])
        del policy['fail_percent']
        self.assertEqual(budget.evaluate(values, policy)['binary']['status'], 'warning')

    def test_app_size_counts_only_bundle_and_failure_preserves_report(self):
        """只统计应用目录内的安装量，超限时仍能读取报告。"""
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            product = replace(release.OFFICIAL, root=root)
            (root / 'target/dist').mkdir(parents=True)
            draft = root / 'target/dist/new.tmp'
            with zipfile.ZipFile(draft, 'w') as z:
                z.writestr('build/Owl.app/Contents/MacOS/owl', b'executable')
                z.writestr('build/Owl.app/Contents/Resources/license', b'1234')
                z.writestr('build/license', b'1234')
                z.writestr('__MACOSX/metadata', b'1234')
            sizes = budget.measure(draft, 'build', product, 'macos-arm64')
            self.assertEqual(sizes, dict(binary=10, installed=14, archive=draft.stat().st_size))
            policy = dict(baseline=dict(sizes, binary=1), warn_percent=3, fail_percent=8)
            (root / 'scripts').mkdir()
            (root / 'scripts/size_limits.json').write_text(json.dumps({'macos-arm64': policy}))
            with patch.dict('os.environ', {'GITHUB_STEP_SUMMARY': str(root / 'summary'), 'GITHUB_ACTIONS': 'true'}):
                with patch('builtins.print'), self.assertRaisesRegex(ValueError, '体积预算'):
                    budget.check(draft, 'build', product, 'macos-arm64')
            self.assertIn('error', (root / 'summary').read_text(encoding='utf-8'))
            report = json.loads((root / 'target/metrics/build.size.json').read_text())
            self.assertEqual(report['metrics']['binary']['status'], 'error')

    def test_windows_includes_runtime_and_requires_program(self):
        """便携包安装大小包含运行库且必须存在主程序。"""
        with tempfile.TemporaryDirectory() as temp:
            draft = Path(temp) / 'windows.zip'
            with zipfile.ZipFile(draft, 'w') as z:
                z.writestr('app/msvcp140.dll', b'12')
            with self.assertRaisesRegex(ValueError, '主程序'):
                budget.measure(draft, 'app', release.OFFICIAL, 'windows-x64')
            with zipfile.ZipFile(draft, 'a') as z:
                z.writestr('app/Owl.exe', b'test')
            sizes = budget.measure(draft, 'app', release.OFFICIAL, 'windows-x64')
            self.assertEqual(sizes['installed'], 6)
            self.assertEqual(sizes['binary'], 4)
