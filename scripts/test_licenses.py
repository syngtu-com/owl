"""分发前检查缺失、过期和未审查的许可材料。"""
from pathlib import Path
import shutil
import tempfile
import unittest
import zipfile

import licenses
import release


class LicenseTests(unittest.TestCase):
    def test_required_materials(self):
        root = release.ROOT
        licenses.verify(root)
        text = (root / licenses.OUTPUT).read_text(encoding='utf-8')
        for name in ['rig', 'rig-agent', 'rig-http', 'rig-reqwest', 'rig-memory', 'rig-core']:
            self.assertIn(f'{name} 0.47.2 | Windows, macOS | MIT |', text)
        self.assertIn('Playgrounds Analytics Inc.', text)
        icons = (root / licenses.LUCIDE).read_text(encoding='utf-8')
        self.assertIn('Lucide Icons and Contributors', icons)
        self.assertIn('Cole Bemis', icons)
        for name in ['COMMERCIAL.md', 'CLA.md', 'CONTRIBUTING.md', 'THIRD_PARTY_SOURCES.md']:
            self.assertTrue((root / name).is_file())
        self.assertIn(licenses.SOURCE, (root / 'THIRD_PARTY_SOURCES.md').read_text(encoding='utf-8'))

    def test_apache_fallback_is_shared_and_delivered(self):
        with tempfile.TemporaryDirectory() as folder:
            item = dict(manifest_path=str(Path(folder) / 'Cargo.toml'), license='Apache-2.0')
            files = licenses.documents(('fixture', '1.0'), item, {})
            self.assertEqual(files, [release.ROOT / licenses.APACHE])
            self.assertIn(licenses.APACHE, licenses.INPUTS)
            self.assertIn(licenses.APACHE, release.license_documents())
            self.assertIn('Apache License', files[0].read_text(encoding='utf-8'))

    def test_changed_lock_and_missing_source_are_rejected(self):
        with tempfile.TemporaryDirectory() as path:
            folder = Path(path)
            for name in [licenses.MANIFEST, *licenses.fingerprints(release.ROOT)]:
                (folder / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(release.ROOT / name, folder / name)
            licenses.verify(folder)
            lock = folder / 'Cargo.lock'
            lock.write_bytes(lock.read_bytes() + b'# changed')
            with self.assertRaises(ValueError):
                licenses.verify(folder)
            shutil.copyfile(release.ROOT / 'Cargo.lock', lock)
            (folder / licenses.SOURCE / 'src/impl.rs').unlink()
            with self.assertRaises(FileNotFoundError):
                licenses.verify(folder)

    def test_new_terms_require_review(self):
        for terms in [None, 'GPL-3.0-only', 'MIT AND AGPL-3.0-only', 'MPL-2.0', 'LicenseRef-New']:
            with self.subTest(terms=terms), self.assertRaises(ValueError):
                licenses.validate_license(('unreviewed', '1.0'), terms)

    def test_macos_archive_requires_notices_inside_app(self):
        with tempfile.TemporaryDirectory() as path:
            archive = Path(path) / 'only-top-level.zip'
            with zipfile.ZipFile(archive, 'w') as bundle:
                for name in release.license_documents():
                    bundle.write(release.ROOT / name, f'Owl/{name}')
            with self.assertRaisesRegex(ValueError, 'Contents/Resources'):
                release.verify_archive(archive, 'Owl', 'macos-arm64')
