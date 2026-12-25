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


class ReleaseSigningTests(unittest.TestCase):
    """使用模拟命令验证候选签名隔离，不接触用户钥匙串。"""

    def test_explicit_self_signed(self):
        """校验固定身份、自签与 Apple 身份冲突和空值拒绝。"""
        with patch.dict(os.environ, {'CI': 'true', 'OWL_MACOS_SELF_SIGN_SHA1': 'c' * 40,
                                     'OWL_MACOS_SIGN_KEYCHAIN': '/test.keychain-db'}, clear=True):
            args = signing_args(Path('.'), 'com.owl.desktop')
            self.assertIn('--timestamp=none', args)
            self.assertIn('certificate leaf = H"' + 'C' * 40 + '"', args[3])
            self.assertEqual(args[-2:], ['--keychain', '/test.keychain-db'])
            os.environ['OWL_MACOS_SIGN_IDENTITY'] = 'B' * 40
            with self.assertRaises(ValueError):
                signing_args(Path('.'), 'com.owl.desktop')
            del os.environ['OWL_MACOS_SIGN_IDENTITY']
            os.environ['OWL_MACOS_SELF_SIGN_SHA1'] = ''
            with self.assertRaises(ValueError):
                signing_args(Path('.'), 'com.owl.desktop')

    def test_restore_search_list_after_failure(self):
        """即使打包失败也还原原有顺序、销毁临时钥匙串并清除 P12 副本。"""
        import sign_macos_ci as signer
        with patch.object(signer, 'security') as sec, patch.object(
                signer.subprocess, 'check_output', return_value='"old one" "old two"'):
            with self.assertRaisesRegex(RuntimeError, '打包失败'):
                with signer.temporary_identity('dGVzdA==', 'test', 'B' * 40) as path:
                    self.assertFalse((Path(path).parent / 'identity.p12').exists())
                    raise RuntimeError('打包失败')
            self.assertEqual(sec.call_args_list[-2].args,
                             ('list-keychains', '-d', 'user', '-s', 'old one', 'old two'))
            sec.assert_called_with('delete-keychain', path)
            self.assertFalse(Path(path).parent.exists())

    def test_candidate_only_and_secret_scope(self):
        """PR、非主分支及自管运行器不可加载私钥，打包子进程不携带 P12 和密码。"""
        import sign_macos_ci as signer
        config = dict(GITHUB_REPOSITORY='syngtu-com/owl', GITHUB_EVENT_NAME='push',
                      GITHUB_REF='refs/heads/main', RUNNER_ENVIRONMENT='github-hosted',
                      GITHUB_SHA='a' * 40, OWL_CANDIDATE_TAG='v2.0.0',
                      OWL_MACOS_P12='dGVzdA==', OWL_MACOS_P12_PASSWORD='mock-password',
                      OWL_MACOS_SELF_SIGN_SHA1='D' * 40)
        with patch.object(signer.sys, 'platform', 'darwin'), patch.object(
                signer.subprocess, 'run') as run, patch.object(signer, 'temporary_identity') as identity:
            for change in [dict(GITHUB_REPOSITORY='other/owl'), dict(GITHUB_EVENT_NAME='pull_request'),
                           dict(GITHUB_EVENT_NAME='workflow_dispatch'), dict(OWL_CANDIDATE_TAG=''),
                           dict(GITHUB_REF='refs/heads/dev'), dict(RUNNER_ENVIRONMENT='self-hosted')]:
                with patch.dict(os.environ, dict(config, **change), clear=True), self.assertRaises(RuntimeError):
                    signer.main()
            identity.assert_not_called()
            run.assert_not_called()
            with patch.dict(os.environ, config, clear=True):
                identity.return_value.__enter__.return_value = 'mock.keychain-db'
                signer.main()
                env = run.call_args.kwargs['env']
                self.assertNotIn('OWL_MACOS_P12', env)
                self.assertNotIn('OWL_MACOS_P12_PASSWORD', env)
                self.assertEqual(env['OWL_MACOS_SIGN_KEYCHAIN'], 'mock.keychain-db')
                self.assertEqual(env['OWL_MACOS_SELF_SIGN_SHA1'], 'D' * 40)

    def test_missing_material_refuses_downgrade(self):
        """无证书、无密码或指纹格式异常均须在导入前中止。"""
        import sign_macos_ci as signer
        with patch.object(signer, 'security') as sec:
            for inputs in [('', 'test', 'A' * 40), ('test', '', 'A' * 40), ('test', 'test', 'bad')]:
                with self.assertRaises(ValueError), signer.temporary_identity(*inputs):
                    self.fail('不能放行不完整的配置')
            sec.assert_not_called()
