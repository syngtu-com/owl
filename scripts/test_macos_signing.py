"""Pure signing policy tests. Do not import or exercise a developer key."""
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from subprocess import CompletedProcess

from package_macos import signing_args


class SigningPolicy(unittest.TestCase):
    def test_priority_and_stable_identity(self):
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
        with tempfile.TemporaryDirectory() as folder, patch.dict(os.environ, {}, clear=True):
            root = Path(folder)
            (root / '.git').mkdir()
            with patch('subprocess.run', return_value=CompletedProcess([], 0, 'malformed')):
                with self.assertRaises(ValueError):
                    signing_args(root, 'test.owl')
