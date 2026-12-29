"""只用模拟事件、临时文件和假 API 验证历史分级、样本复用及失败保护。
@author Andersen
"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest
from unittest.mock import patch

import ci_plan
import compatibility as compat
import upgrade_plan as plan


def published(name, date='2026-01-01', **flags):
    """模拟 GitHub 的发行时间，未发布的标签不应成为基线。"""
    return dict(dict(tag_name=name, published_at=date, prerelease=False, draft=False), **flags)


class PlanTests(unittest.TestCase):
    """完整版本范围的判断不依赖本机标签、登录或远程运行记录。"""

    def setUp(self):
        """同时包含同名重跑、草稿、预发布和真正的上一版。"""
        self.releases = [published('v2.0.6', '2026-02-01'), published('v2.0.5'),
                         published('v3.0.0', '2026-03-01', draft=True),
                         published('v2.0.8', '2026-04-01', prerelease=True)]
        self.pin = 'a' * 40
        self.weekly = 'success'

    def api(self, method, path):
        """仅允许查发行、轻量标签及最近周检，禁止写远端。"""
        self.assertEqual(method, 'GET')
        if path.startswith('/releases?'):
            offset = (int(path.rsplit('=', 1)[1]) - 1) * 100
            return self.releases[offset:offset+100]
        if path.startswith('/git/ref/tags/'):
            return dict(ref='refs/tags/' + path.split('/')[-1], object=dict(type='commit', sha=self.pin))
        self.assertEqual(path, '/actions/workflows/build.yml/runs?event=schedule&branch=main&per_page=1')
        return dict(workflow_runs=[dict(conclusion=self.weekly)])

    def test_previous_stable_paginated(self):
        """跨页取上一稳定版本，不取最新标签、预发布或当前候选。"""
        self.releases[:0] = [published('v2.0.9', draft=True)] * 100
        self.assertEqual(plan.previous(self.api, 'v2.0.6'), ('2.0.5', self.pin))
        self.releases = []
        with self.assertRaises(ValueError):
            plan.previous(self.api, 'v2.0.6')

    @patch('upgrade_plan.historical_reason', return_value='')
    def test_scope_and_failed_weekly(self, risk):
        """低风险也要验收上一版。周检异常、跨主版本和未知改动均扩大范围。"""
        head = 'b' * 40
        selected, _ = plan.plan(self.api, 'candidate', 'v2.0.6', head)
        self.assertEqual(selected, {'2.0.5': self.pin})
        risk.assert_called_once_with(self.pin, head)
        for result in ('failure', 'cancelled', None):
            self.weekly = result
            self.assertEqual(len(plan.plan(self.api, 'candidate', 'v2.0.6', head)[0]), 4)
        self.weekly = 'success'
        self.assertEqual(len(plan.plan(self.api, 'candidate', 'v3.0.0', head)[0]), 4)
        risk.return_value = '存储'
        self.assertEqual(len(plan.plan(self.api, 'candidate', 'v2.0.6', head)[0]), 4)

    def test_deduplication_and_history(self):
        """同版只跑一次。2.0.4 正式公开前不自动引入该基线。"""
        for level in ['history', 'acceptance']:
            self.releases = [published('v2.0.3')]
            self.assertEqual(list(plan.plan(self.api, level, '', 'b'*40)[0]),
                             ['2.0.3', '1.0.6', '2.0.0'])
            self.releases = [published('v2.0.4')]
            with self.assertRaises(ValueError):
                plan.plan(self.api, level, '', 'b'*40)
            self.pin = compat.BASELINES['2.0.4']
            self.assertEqual(plan.plan(self.api, level, '', 'b'*40)[0], compat.BASELINES)
            self.pin = 'a' * 40

    @patch('upgrade_plan.subprocess.check_output')
    def test_full_diff_and_version_noise(self, git):
        """比较整批改动，跨目录移动和依赖变化不能被最后的版本提交掩盖。"""
        before, after = 'a'*40, 'b'*40
        cargo = b'[workspace.package]\nversion = "2.0.4"\n'
        lock = b'name = "owl-storage"\nversion = "2.0.4"\n'
        git.side_effect = [b'', b'Cargo.lock\0Cargo.toml\0scripts/publish.py\0frontend/src/layouts/A.vue\0',
                           lock, lock.replace(b'2.0.4', b'2.0.5'), cargo, cargo.replace(b'2.0.4', b'2.0.5')]
        self.assertFalse(plan.historical_reason(before, after))
        self.assertIn('--no-renames', git.call_args_list[1].args[0])
        self.assertEqual(git.call_args_list[1].args[0][-3:], [before, after, '--'])
        for path in ['migrations/016.sql', 'crates/owl-core/src/model.rs', 'crates/owl-storage/src/lib.rs',
                     'scripts/compatibility.py', 'scripts/owl.iss', 'unknown']:
            git.side_effect = [b'', path.encode() + b'\0docs/new.md\0']
            self.assertTrue(plan.historical_reason(before, after))
        git.side_effect = [b'', b'Cargo.lock\0', lock, lock + b'name = "other"']
        self.assertTrue(plan.historical_reason(before, after))
        git.side_effect = subprocess.CalledProcessError(128, 'git')
        self.assertTrue(plan.historical_reason(before, after))

    def test_workflow_boundaries(self):
        """历史回归不走签名、客户端编译及候选汇总，样本不混入发行包。"""
        self.assertEqual(ci_plan.scope('schedule', {}, 'a'*40, ''), 'history')
        self.assertEqual(ci_plan.classify(['migrations/016.sql']), 'acceptance')
        source = (compat.ROOT / '.github/workflows/build.yml').read_text(encoding='utf-8')
        self.assertIn("cron: '37 20 * * 0'", source)
        self.assertEqual(source.count('scripts/compatibility.py --stage prepare'), 1)
        self.assertIn('artifact-ids: ${{ needs.plan.outputs.fixtures }}', source)
        self.assertIn('OWL_FIXTURE_DIGEST: ${{ needs.plan.outputs.digest }}', source)
        self.assertIn('校验分级升级、草稿回写与重开', source)
        self.assertIn('pattern: owl-*', source)
        self.assertNotIn('upgrade-inputs', source.split('\n  candidate:\n')[1])


class FixtureTests(unittest.TestCase):
    """模拟两个固定版本，验证缓存分区和跨作业的完整性约束。"""

    def setUp(self):
        """只写入临时字节，不接触真实应用目录。"""
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        output = patch('compatibility.report')
        output.start()
        self.addCleanup(output.stop)
        self.root = Path(temp.name)
        self.bases = {'2.0.7': 'a' * 40, '2.0.8': 'b' * 40}

    @staticmethod
    def generate(out, version, pin, online):
        """生成最小的缓存封装，模拟历史编译结果。"""
        for name in compat.DATABASES:
            (out / name).write_bytes(name.encode())
        meta = dict(version=version, pin=pin, driver=compat.fingerprint(), created=int(time.time()),
                    files={name: compat.digest(out / name) for name in compat.DATABASES})
        (out / 'manifest.json').write_text(json.dumps(meta), encoding='utf-8')

    def test_hit_loss_corruption_and_expiration(self):
        """损坏及过期只重建对应版本。消费者拒绝污染，不能自己重建。"""
        with patch('compatibility.generate', side_effect=self.generate) as generate:
            compat.prepare(self.bases, self.root)
            compat.prepare(self.bases, self.root)
            self.assertEqual(generate.call_count, 2)
            folder = self.root / ('a'*40)
            for name in ('mail.sqlite', 'runtime.sqlite', 'manifest.json'):
                (folder / name).write_bytes(b'invalid')
                with self.assertRaises(ValueError):
                    compat.bundle_digest(self.bases, self.root)
                generate.reset_mock()
                compat.prepare(self.bases, self.root)
                generate.assert_called_once()
                self.assertEqual(generate.call_args.args[1], '2.0.7')
            with patch('compatibility.time.time', return_value=time.time() + compat.LIFETIME + 1):
                with self.assertRaises(ValueError):
                    compat.bundle_digest(self.bases, self.root)
            with patch('compatibility.fingerprint', return_value='changed'):
                with self.assertRaises(ValueError):
                    compat.bundle_digest(self.bases, self.root)

    def test_reject_paths_and_extra_files(self):
        """版本和提交不能注入路径。样本目录严禁夹带其他文件。"""
        for bad in ({}, {'../2.0.0': 'a'*40}, {'2.0.0': 'a'*40}, {'2.0.7': 'main'}):
            with self.assertRaises(ValueError):
                compat.validate(bad)
        with patch('compatibility.generate', side_effect=self.generate):
            compat.prepare(self.bases, self.root)
        (self.root / ('a'*40) / 'unexpected').touch()
        with self.assertRaises(ValueError):
            compat.bundle_digest(self.bases, self.root)

    def test_transfer_requires_producer_digest(self):
        """平台严格绑定生成任务的摘要，即使样本和本地清单一起被替换也要停止。"""
        with patch('compatibility.generate', side_effect=self.generate):
            compat.prepare(self.bases, self.root)
        env = dict(OWL_BASELINES=json.dumps(self.bases), OWL_FIXTURE_DIGEST='0'*64)
        with patch.object(compat, 'INPUTS', self.root), patch.dict(os.environ, env), \
                patch('sys.argv', ['compatibility.py', '--stage', 'verify']), \
                patch('compatibility.exercise') as exercise:
            with self.assertRaisesRegex(ValueError, '摘要'):
                compat.main()
            exercise.assert_not_called()
            os.environ['OWL_FIXTURE_DIGEST'] = compat.bundle_digest(self.bases, self.root)
            compat.main()
            exercise.assert_called_once()
