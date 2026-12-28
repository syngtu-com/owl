"""公开源码的文件边界和图标检查。

@author Andersen
"""
import os
import re
from urllib.parse import unquote
import struct
import unittest

from compile_release import release_environment
from release import verify_build_paths
from check import PUBLIC_DOCS, PUBLIC_SCREENSHOTS, ROOT, check_icon, check_path, check_public_files


class PublicFilesTests(unittest.TestCase):
    """在本地检查和两个平台的构建流程中执行同一组发布约束。"""

    def test_official_microsoft_id(self):
        """普通构建不受限制，正式候选必须精确匹配已登记的公开应用。"""
        import hashlib
        from unittest.mock import patch
        from compile_release import check_microsoft_id
        sample = '12345678-1234-4234-8234-123456789abc'
        for value in ['', sample, 'invalid']:
            with self.assertRaisesRegex(ValueError, 'OWL_MICROSOFT_CLIENT_ID'):
                check_microsoft_id({'OWL_MICROSOFT_CLIENT_ID': value})
        with patch('compile_release.MICROSOFT_ID_SHA256', hashlib.sha256(sample.encode()).hexdigest()):
            check_microsoft_id({'OWL_MICROSOFT_CLIENT_ID': sample})

    def test_release_paths(self):
        """自定义缓存目录可包含空格，路径映射与已有编译参数应同时生效。"""
        env = {'RUSTFLAGS': '-C opt-level=z', 'CARGO_HOME': str(ROOT / 'build cache')}
        flags = release_environment(env)['CARGO_ENCODED_RUSTFLAGS'].split('\x1f')
        self.assertEqual(flags[:2], ['-C', 'opt-level=z'])
        self.assertIn(f'--remap-path-prefix={ROOT / "build cache"}=/build/cargo', flags)
        env['CARGO_ENCODED_RUSTFLAGS'] = '--cfg\x1ffeature="one two"'
        self.assertTrue(release_environment(env)['CARGO_ENCODED_RUSTFLAGS'].startswith(
            env['CARGO_ENCODED_RUSTFLAGS'] + '\x1f'))

    def test_embedded_build_path(self):
        """在归档前拒绝两种常见字符串编码的本机路径。"""
        for encoding in ('utf-8', 'utf-16le'):
            with self.assertRaises(ValueError):
                verify_build_paths((str(ROOT) + os.sep + 'src').encode(encoding))
        verify_build_paths(b'/build/owl/src')

    def test_checkout(self):
        """当前索引和图标必须与公开范围相符。"""
        check_public_files()

    def test_local_materials(self):
        """覆盖强制暂存、嵌套目录、大小写和数据库辅助文件。"""
        for path in ('notes.md', 'docs/draft.md', 'assets/design.txt', 'docs/private/notes.md',
                     'assets/windows/other.manifest',
                     'src/.env.local', 'data/mail.sqlite-wal', 'test/data.EML', 'old.bundle',
                     'app/key.p12', 'local/bootstrap.json', 'nested/internal/table.csv'):
            with self.subTest(path=path), self.assertRaises(ValueError):
                check_path(path, '100644')
        with self.assertRaises(ValueError):
            check_path('README.md', '120000')
        check_path('README.md', '100644')
        check_path('assets/providers/LICENSE', '100644')
        check_path('assets/windows/app.manifest', '100644')
        check_path('docs/design-system.md', '100644')

    def test_document_links(self):
        """只核对站内相对链接，不请求外网，不读取仓库外的文件。"""
        for name in PUBLIC_DOCS:
            page = ROOT / name
            source = page.read_text(encoding='utf-8')
            for link in re.findall(r'(?:href="|src="|\]\()([^")#]+)', source):
                if ':' in link:
                    continue
                target = (page.parent / unquote(link)).resolve()
                with self.subTest(page=name, link=link):
                    self.assertTrue(target.is_relative_to(ROOT) and target.exists())

    def test_public_screenshots(self):
        """仅允许审核过的模拟邮件产品截图，拒绝其他本机截屏。"""
        readme = (ROOT / 'README.md').read_text(encoding='utf-8')
        guide = (ROOT / 'docs/user-guide.md').read_text(encoding='utf-8')
        names = ('inbox', 'compose', 'tasks', 'matrix', 'assistant', 'reports',
                 'automation', 'security', 'appearance')
        self.assertEqual(PUBLIC_SCREENSHOTS, {f'docs/screenshots/v2/{name}.png' for name in names})
        for language in ('en', 'ja', 'ko', 'zh-Hant'):
            translated = (ROOT / 'docs/readme' / f'{language}.md').read_text(encoding='utf-8')
            for name in names:
                self.assertIn(f'(../screenshots/v2/{name}.png)', translated, language)
        for path in PUBLIC_SCREENSHOTS:
            check_path(path, '100644')
            self.assertIn(f'({path})', readme)
            self.assertIn(f"({path.removeprefix('docs/')})", guide)
            data = (ROOT / path).read_bytes()
            check_icon(data)
            width, height = struct.unpack_from('>II', data, 16)
            self.assertGreaterEqual(width, 2400)
            self.assertGreaterEqual(height, 1400)
        with self.assertRaises(ValueError):
            check_path('docs/screenshots/v2/other.png', '100644')
        with self.assertRaises(ValueError):
            check_path('docs/screenshots/inbox.png', '100644')

    def test_extra_icon_data(self):
        """插入额外文本块、截断或附加数据均应中止校验。"""
        icon = (ROOT / 'assets/owl-icon.png').read_bytes()
        block = struct.pack('>I4sI', 0, b'tEXt', 0)
        for invalid in (icon[:-12] + block + icon[-12:], icon[:-1], icon + b'x',
                        icon.replace(b'eXIfMM', b'eXIfII', 1)):
            with self.assertRaises(ValueError):
                check_icon(invalid)
