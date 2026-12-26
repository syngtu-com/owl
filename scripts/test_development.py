"""验证独立构建、可选开发目录与合成邮件的隔离。

@author Andersen
"""
import os
from pathlib import Path
from subprocess import CompletedProcess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from project import development_paths
from package_macos import signing_args


class DevelopmentTests(unittest.TestCase):
    """不依赖个人开发数据和证书，检查新旧检出目录的默认行为。"""

    def test_optional_paths(self):
        """保留已有开发应用位置，样本目录移除后允许独立运行。"""
        with TemporaryDirectory() as tmp, patch.dict(os.environ, {}, clear=True):
            root = Path(tmp)
            (root / '.git').mkdir()
            with patch('project.ROOT', root), patch('project.subprocess.run') as run:
                run.side_effect = [CompletedProcess([], 0, str(root)),
                                   CompletedProcess([], 0, str(root / 'absent'))]
                development_paths()
                self.assertEqual(os.environ['OWL_DEVELOPMENT_BUNDLE_DIR'], str(root))
                self.assertNotIn('OWL_DEVELOPMENT_SAMPLES', os.environ)
                os.environ['CI'] = 'true'
                development_paths()
                self.assertEqual(run.call_count, 2)

    def test_development_microsoft(self):
        """仅本机开发编译按需读取，显式空值与 CI 均不能读取本机配置。"""
        from dev import development_microsoft
        key = 'OWL_MICROSOFT_CLIENT_ID'
        with TemporaryDirectory() as tmp, patch.dict(os.environ, {}, clear=True):
            root = Path(tmp)
            (root / '.git').mkdir()
            with patch('dev.ROOT', root), patch('dev.subprocess.run') as run:
                run.return_value = CompletedProcess([], 0, 'demo\n')
                development_microsoft()
                self.assertEqual(os.environ[key], 'demo')
                self.assertIn('owl.microsoftClientId', run.call_args.args[0])
                os.environ[key] = ''
                development_microsoft()
                self.assertEqual(os.environ.pop(key), '')
                os.environ['CI'] = 'true'
                development_microsoft()
                self.assertNotIn(key, os.environ)
                run.assert_called_once()

    def test_signing_preference(self):
        """正式和开发共用本机签名选择顺序，应用标识仍保持独立。"""
        with TemporaryDirectory() as tmp, patch.dict(os.environ, {}, clear=True):
            root = Path(tmp)
            (root / '.git').mkdir()
            with patch('package_macos.subprocess.run') as run:
                run.side_effect = [CompletedProcess([], 0, 'A' * 40), CompletedProcess([], 1),
                                   CompletedProcess([], 0, 'B' * 40)]
                self.assertEqual(signing_args(root, 'com.owl.desktop')[1], 'A' * 40)
                self.assertIn('owl.officialSigningCertificate', run.call_args.args[0])
                args = signing_args(root, 'com.owl.desktop.development')
                self.assertEqual(args[1], 'B' * 40)
                self.assertIn('com.owl.desktop.development', args[3])
                self.assertIn('owl.macosSigningCertificate', run.call_args.args[0])

    def test_benchmark_rejects_unknown_data_directory(self):
        """没有可隔离的应用身份时，不允许启动待测程序。"""
        from benchmark_macos import check_profile
        with TemporaryDirectory() as tmp:
            binary = Path(tmp) / 'owl'
            binary.write_bytes(b'owl-build/other/0.7.0/end')
            with self.assertRaisesRegex(ValueError, '数据目录'):
                check_profile(binary)
            for profile in ('development', 'official'):
                binary.write_bytes(f'owl-build/{profile}/1.0.0/end'.encode())
                check_profile(binary)

    def test_benchmark_fixture_is_isolated_and_has_no_credentials(self):
        """性能样本只使用无效域名，并拒绝覆盖已有数据库。"""
        import json
        import sqlite3
        from benchmark_macos import seed
        with TemporaryDirectory() as tmp:
            seed(Path(tmp), 11)
            with self.assertRaises(FileExistsError):
                seed(Path(tmp), 11)
            db = sqlite3.connect(Path(tmp) / 'mail.sqlite')
            try:
                profiles = json.loads(db.execute("SELECT value FROM preferences WHERE key='profiles'").fetchone()[0])
                self.assertFalse(profiles.get('vault'))
                self.assertTrue(all(a['email'].endswith('.invalid') for a in profiles['accounts']))
                self.assertEqual(db.execute('SELECT COUNT(*), COUNT(DISTINCT account) FROM messages').fetchone(), (11, 2))
            finally:
                db.close()

    def test_sample_data_stays_out_of_client(self):
        """有本机样本时核对独立索引，未配置时仍验证内置示例和离线入口。"""
        from release import ROOT
        source = (ROOT / 'src/offline.rs').read_text(encoding='utf-8')
        self.assertIn('sample.example.invalid', source)
        with patch.dict(os.environ):
            development_paths()
            directory = os.getenv('OWL_DEVELOPMENT_SAMPLES')
        if not directory:
            return
        folder = Path(directory)
        rows = [line.split('\t') for line in (folder / 'samples.tsv').read_text(encoding='utf-8').splitlines()]
        self.assertEqual(len({tuple(row[:-1]) for row in rows}), len(rows))
        self.assertEqual({row[0] for row in rows}, {'mail', 'image'})
        for row in rows:
            self.assertEqual(len(row), 5 if row[0] == 'mail' else 3)
            self.assertEqual(Path(row[-1]).name, row[-1])
            self.assertFalse((folder / row[-1]).is_symlink())
            self.assertTrue((folder / row[-1]).is_file())
            self.assertNotIn(row[-2], source)
