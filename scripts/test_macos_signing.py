"""仅验证签名选择规则，测试过程不导入或使用开发者密钥。

@author Andersen
"""
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from subprocess import CompletedProcess

from package_macos import signing_args


class SigningPolicy(unittest.TestCase):
    """验证签名来源优先级与证书错误时的拒绝行为。"""
    def test_priority_and_stable_identity(self):
        """显式证书优先于本地固定身份，持续使用相同的标识要求。"""
        with tempfile.TemporaryDirectory() as folder, patch.dict(os.environ, {}, clear=True):
            root = Path(folder)
            bundle = 'test.owl'
            self.assertEqual(signing_args(root, bundle), ['--sign', '-'])
            (root / '.git').mkdir()
            pin = 'F' * 40
            with patch('subprocess.run', return_value=CompletedProcess([], 0, pin)):
                args = signing_args(root, bundle)
                self.assertEqual(args[:2], ['--sign', pin])
                self.assertIn(f'=designated => identifier "{bundle}" and certificate leaf = H"{pin}"', args)
                self.assertNotEqual(args, signing_args(root, bundle + '.development'))
                os.environ['CI'] = 'true'
                self.assertEqual(signing_args(root, bundle), ['--sign', '-'])
                os.environ['OWL_MACOS_SIGN_IDENTITY'] = 'A' * 40
                self.assertIn('runtime', signing_args(root, bundle))
                os.environ['OWL_MACOS_SIGN_IDENTITY'] = '-'
                with self.assertRaises(ValueError):
                    signing_args(root, bundle)

    def test_malformed_pin_never_downgrades_to_adhoc(self):
        """无效证书指纹应报错，避免静默切换为临时签名。"""
        with tempfile.TemporaryDirectory() as folder, patch.dict(os.environ, {}, clear=True):
            root = Path(folder)
            (root / '.git').mkdir()
            with patch('subprocess.run', return_value=CompletedProcess([], 0, 'malformed')):
                with self.assertRaises(ValueError):
                    signing_args(root, 'test.owl')
