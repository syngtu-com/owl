"""使用临时目录验证图标、链接环境及签名边界，无需真实签名身份。

@author Andersen
"""
import os
from pathlib import Path
import plistlib
import struct
import tempfile
import unittest
from unittest.mock import patch

import build_icons
import msvc
import package_macos
from release import OFFICIAL


class BuildToolTests(unittest.TestCase):
    """覆盖原生图标、链接工具链与应用包替换边界。"""
    def test_windows_icon_offsets_and_maximum_size(self):
        """核对图标目录的绝对偏移和最大尺寸的零值编码。"""
        icons = [(16, build_icons.PNG + b'a'), (256, build_icons.PNG + b'bc')]
        data = build_icons.encode_ico(icons)
        self.assertEqual(struct.unpack_from('<HHH', data), (0, 1, 2))
        for index, (size, png) in enumerate(icons):
            entry = struct.unpack_from('<BBBBHHII', data, 6 + 16 * index)
            self.assertEqual(entry[:6], (size % 256, size % 256, 0, 0, 1, 32))
            length, start = entry[6:]
            self.assertEqual(data[start:start + length], png)

    def test_icns_preserves_native_layers_and_unknown_layouts(self):
        """仅压缩已识别的图片层，未知或不完整结构应保持原样。"""
        def chunk(tag, body):
            """构造包含自身头长度的图标数据块。"""
            return struct.pack('>4sI', tag, len(body) + 8) + body
        native = chunk(b'ic04', b'ARGB')
        png = build_icons.PNG + b'data'
        data = chunk(b'icns', native + chunk(b'ic11', png))
        def shrink(value):
            """通过缩短测试字节串模拟无损压缩器。"""
            return value[:-1]
        self.assertEqual(build_icons.optimize_icns(data, shrink),
                         chunk(b'icns', native + chunk(b'ic11', png[:-1])))
        for original in (data[:-1], chunk(b'icns', chunk(b'TOC ', png)), chunk(b'icns', b'bad')):
            self.assertEqual(build_icons.optimize_icns(original, shrink), original)

    def test_ci_checks_the_host_linker_before_running_rust(self):
        """宿主和目标必须解析到同一套微软链接工具。"""
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            linker = root / 'bin/Hostx64/x64/link.exe'
            linker.parent.mkdir(parents=True)
            linker.touch()
            with patch.dict(os.environ, VCToolsInstallDir=temp, GITHUB_ENV=str(root / 'env'),
                            GITHUB_PATH=str(root / 'path')):
                msvc.configure()
                self.assertEqual((root / 'path').read_text(encoding='utf-8').strip(), str(linker.parent))
                self.assertEqual((root / 'env').read_text(encoding='utf-8').strip(), f'{msvc.LINKER}={linker}')
                with patch.object(msvc.shutil, 'which', return_value=None), self.assertRaises(ValueError):
                    msvc.verify()
                os.environ[msvc.LINKER] = str(linker)
                with patch.object(msvc.shutil, 'which', return_value=str(linker)), patch.object(msvc.subprocess, 'run') as run:
                    msvc.verify()
                    self.assertEqual(run.call_count, 2)

    @patch.object(package_macos, 'verify_binary')
    @patch.object(package_macos, 'sign')
    def test_repack_drops_stale_files_only_after_success_and_keeps_preview_env(self, sign, verify):
        """打包失败保留旧应用，成功后移除陈旧资源并继承验收目录。"""
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / OFFICIAL.binary).write_bytes(f'owl-build/official/{package_macos.project_version()}/end'.encode())
            app = package_macos.assemble(OFFICIAL, root, True)
            plist = app / 'Contents/Info.plist'
            info = plistlib.loads(plist.read_bytes())
            info['LSEnvironment'][OFFICIAL.data_env] = 'custom'
            plist.write_bytes(plistlib.dumps(info))
            stale = app / 'Contents/Resources/vendor/obsolete'
            stale.touch()
            sign.side_effect = ValueError('invalid signature')
            with self.assertRaisesRegex(ValueError, 'invalid signature'):
                package_macos.assemble(OFFICIAL, root, True)
            self.assertTrue(stale.exists())
            sign.side_effect = None
            package_macos.assemble(OFFICIAL, root, True)
            self.assertFalse(stale.exists())
            self.assertEqual(plistlib.loads(plist.read_bytes()), info)
            self.assertTrue((app / 'Contents/Resources/third-party/LICENSE-APACHE-2.0').is_file())
            standard = package_macos.assemble(OFFICIAL, root, False)
            self.assertNotIn('LSEnvironment', plistlib.loads((standard / 'Contents/Info.plist').read_bytes()))
