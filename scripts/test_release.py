"""验证发布标签、平台归档和校验清单的拒绝边界，不启动应用或访问用户数据。

@author Andersen
"""
import hashlib
import json
import os
import re
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import release


class ReleaseTests(unittest.TestCase):
    """覆盖错误版本、错误架构和不完整分发等发布风险。"""

    def assert_vendor_documents(self, bundle, prefix):
        """核对正式包中的上游许可证和补丁说明。"""
        for document in [
            'LICENSE', 'NOTICE', 'TRADEMARK.md', *release.licenses.TERMS, 'third-party/LICENSE-APACHE-2.0', 'assets/providers/LICENSE',
            'COMMERCIAL.md', 'THIRD_PARTY_SOURCES.md', 'THIRD_PARTY_LICENSES.txt',
            'third-party/LICENSE-LUCIDE', 'third-party/option-ext-0.2.0/src/lib.rs',
            'third-party/option-ext-0.2.0/src/impl.rs', 'third-party/option-ext-0.2.0/LICENSE.txt',
            'vendor/gpui_platform_macos/LICENSE-APACHE',
            'vendor/gpui_platform_macos/PATCHES.md',
            'vendor/core-text/COPYRIGHT',
            'vendor/core-text/LICENSE-APACHE',
            'vendor/core-text/LICENSE-MIT',
            'vendor/core-text/PATCHES.md',
        ]:
            with self.subTest(document=document):
                self.assertEqual(bundle.read(f'{prefix}/{document}'),
                                 (release.ROOT / document).read_bytes())

    @unittest.skipIf(os.name == 'nt', 'DMG 只在 macOS 制作，Windows 创建链接可能需要管理员权限')
    def test_dmg_stages_only_signed_app_and_install_target(self):
        """保留应用内部的许可和可选版本记录，禁止将 ZIP 外层文件复制到安装界面。"""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            payload = root / 'unpacked'
            resources = Path('Owl.app/Contents/Resources')
            release.copy_license_documents(payload / resources)
            for name in ('README.md', 'LICENSE', 'NOTICE', 'other.txt'):
                (payload / name).write_text('outer')
            (payload / 'assets').mkdir()
            (payload / 'source.rev').write_text('a' * 40)
            stage = root / 'stage'
            release.installers.stage_disk_image(payload, stage)
            self.assertEqual({item.name for item in stage.iterdir()}, {'Owl.app', 'Applications', 'source.rev'})
            self.assertEqual(os.readlink(stage / 'Applications'), '/Applications')
            self.assertEqual((stage / 'source.rev').read_text(), 'a' * 40)
            for name, source in release.OFFICIAL.sources().items():
                self.assertEqual((stage / resources / name).read_bytes(), source.read_bytes())

    @unittest.skipIf(os.name == 'nt', '仅验证 macOS 安装卷')
    def test_dmg_rejects_linked_app(self):
        """拒绝从 ZIP 的应用链接引入其他目录。"""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'Owl.app').symlink_to(root, target_is_directory=True)
            with self.assertRaisesRegex(ValueError, 'Owl.app'):
                release.installers.stage_disk_image(root, root / 'stage')

    def test_runtime_inventory_excludes_personal_files(self):
        """清单只记录当前包顶层运行库，禁止把个人数据交给升级清理。"""
        with tempfile.TemporaryDirectory() as temp:
            payload = Path(temp) / 'bundle'
            payload.mkdir()
            required = ['msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll']
            for name in [*required, 'personal.dll', 'draft.eml', 'storage.json', 'credentials.sqlite']:
                (payload / name).write_bytes(b'fixture')
            manifest = release.installers.runtime_inventory(payload, '1.0.0')
            self.assertEqual(manifest.name, 'owl-runtime-v1.0.0.json')
            data = json.loads(manifest.read_bytes())
            self.assertEqual(data['files'], {name: hashlib.sha256(b'fixture').hexdigest() for name in required})

    def test_windows_coverage_respects_prior_directory_and_personal_files(self):
        """离线模拟同版覆盖与卸载，若安装程序替换未知内容，验收必须报错。"""
        installer = release.installers
        for corrupt in (None, 'upgrade', 'uninstall'):
            with self.subTest(corrupt=corrupt), tempfile.TemporaryDirectory() as folder:
                root = Path(folder)
                payload = root / 'payload'
                payload.mkdir()
                (payload / 'Owl.exe').write_bytes(b'program')
                setup = root / 'setup.exe'
                manifest = root / 'runtime.json'
                manifest.write_bytes(b'{}')
                # 临时目录可能包含 Windows 短名或 macOS /var 别名。
                dest = root.resolve(strict=True) / 'Install Test'
                steps = []

                def simulate(args, **kwargs):
                    """模拟首次显式路径、沿用上次安装位置、卸载应用文件三步。"""
                    if args[0] == setup:
                        stage = 'upgrade' if steps else 'install'
                        flags = [arg for arg in args[1:] if arg.startswith('/DIR=')]
                        self.assertEqual(flags, [] if steps else [f'/DIR={dest}'])
                        self.assertIn('/LANG:en' if steps else '/LANG:zh', args)
                        self.assertIn('/VERYSILENT', args)
                        self.assertNotIn('/NOICONS', args)
                        dest.mkdir(exist_ok=True)
                        (dest / 'Owl.exe').write_bytes(b'program')
                        (dest / manifest.name).write_bytes(manifest.read_bytes())
                    else:
                        self.assertEqual(args[0], dest / 'unins000.exe')
                        stage = 'uninstall'
                        (dest / 'Owl.exe').unlink()
                    steps.append(stage)
                    if corrupt == stage:
                        (dest / 'notes' / 'draft.eml').write_bytes(b'changed')

                with patch.object(installer, 'os') as environment, \
                        patch.object(installer, 'check_windows_registration') as registration, \
                        patch.object(installer.subprocess, 'run', side_effect=simulate):
                    environment.name = 'nt'
                    environment.environ = {'OWL_INSTALLER_RUNNER': 'github-hosted'}
                    if corrupt:
                        with self.assertRaisesRegex(ValueError, '自建文件'):
                            installer.check_windows_install(payload, setup, manifest, '2.0.0', real_binary=False)
                    else:
                        installer.check_windows_install(payload, setup, manifest, '2.0.0', real_binary=False)
                        self.assertEqual(steps, ['install', 'upgrade', 'uninstall'])
                        self.assertEqual([call.args for call in registration.call_args_list],
                                         [(dest, False), (dest, True), (dest, True), (dest, False)])

    def test_install_languages(self):
        """安装器自有提示逐项配对，不读取客户端偏好，不改变静默重启条件。"""
        source = (release.ROOT / 'scripts/owl.iss').read_text(encoding='utf-8-sig')
        messages = source.split('[CustomMessages]')[1].split('[Files]')[0]
        for language in ('en', 'zh'):
            self.assertIn(f'Name: "{language}"; MessagesFile:', source)
            self.assertEqual(sorted(re.findall(rf'^{language}\.(\w+)=.+$', messages, re.M)),
                             ['LaunchOwl', 'QuitFirst', 'RequestQuit'])
        # 即使没有 Windows 编译器也要覆盖常见的安装、覆盖升级与卸载异常。
        section = source.split('[Messages]')[1].split('[CustomMessages]')[0]
        labels = re.findall(r'^zh\.(\w+)=(.+)$', section, re.M)
        catalog = dict(labels)
        self.assertEqual(len(catalog), len(labels))
        for key, params in {
            'DiskSpaceWarning': ['%1', '%2'], 'ErrorCreatingDir': ['%1'],
            'ErrorCopying': [], 'ErrorReplacingExistingFile': [], 'ErrorRestartReplace': [],
            'UninstallNotFound': ['%1'], 'UninstallOpenError': ['%1'],
            'UninstallDataCorrupted': ['%1'], 'UninstallUnsupportedVer': ['%1'],
        }.items():
            self.assertRegex(catalog[key], r'[\u4e00-\u9fff]')
            self.assertEqual(re.findall(r'%[1-9]', catalog[key]), params)
        self.assertNotIn('owl.language', source)
        self.assertIn('Flags: nowait postinstall skipifsilent', source)
        self.assertIn("WizardSilent and (ExpandConstant('{param:OWLUPDATE|0}') = '1')", source)
        self.assertIn('if WizardSilent then Exit;', source)

    def test_readme_links_and_downloads(self):
        """各语言互链完整，徽章指向本项目，截图及站内文档真实存在。"""
        pages = {release.ROOT / 'README.md'} | {
            release.ROOT / 'docs/readme' / f'{lang}.md' for lang in ('en', 'zh-Hant', 'ja', 'ko')}
        for page in pages:
            with self.subTest(page=page.name):
                source = page.read_text(encoding='utf-8')
                self.assertIn('github.com/syngtu-com/owl/releases/latest', source)
                self.assertIn('img.shields.io/github/v/release/syngtu-com/owl', source)
                links = set()
                for url in re.findall(r'(?:href="|src="|\]\()([^")#]+)', source):
                    if '://' not in url:
                        path = (page.parent / url).resolve()
                        self.assertTrue(path.is_dir() if url.endswith('/') else path.is_file(), url)
                        links.add(path)
                self.assertTrue(pages - {page} <= links)

    def test_release_rejects_development(self):
        """无论是否提供程序，开发身份都不得经过发行归档路径。"""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            with self.assertRaisesRegex(ValueError, '只允许打包正式版'):
                release.package('macos-arm64', release.project_version(), root, root, release.DEVELOPMENT)
            self.assertFalse(list(root.iterdir()))

    def test_finder_small_icons_use_native_argb(self):
        """避免把 Finder 的小图层重新打成会显示彩色噪点的 icp4/icp5。"""
        data = (release.ROOT / 'assets/Owl.icns').read_bytes()
        self.assertEqual(struct.unpack_from('>4sI', data), (b'icns', len(data)))
        offset = 8
        layers = {}
        while offset < len(data):
            kind, size = struct.unpack_from('>4sI', data, offset)
            self.assertGreater(size, 8)
            self.assertLessEqual(offset + size, len(data))
            layers[kind] = data[offset + 8:offset + size]
            offset += size
        for kind in (b'ic04', b'ic05'):
            self.assertEqual(layers[kind][:4], b'ARGB')
        for kind in (b'icp4', b'icp5'):
            self.assertNotIn(kind, layers)
        for kind, pixels in [(b'ic11', 32), (b'ic12', 64)]:
            self.assertEqual(struct.unpack_from('>II', layers[kind], 16), (pixels, pixels))

    def test_license_choice_and_attribution(self):
        """许可、权利人、官网及跨平台发布资源应一致。"""
        owner = '四川方寸星图科技有限公司'
        homepage = 'https://www.syngtu.com'
        notice = f'Required Notice: Copyright 2026 {owner} ({homepage})'
        for name in ('LICENSE', 'NOTICE'):
            content = (release.ROOT / name).read_text(encoding='utf-8')
            self.assertIn(notice, content.splitlines())
            for slug in ('noncommercial', 'internal-use'):
                self.assertIn(f'https://polyformproject.org/licenses/{slug}/1.0.0', content)
        for term in release.licenses.TERMS:
            self.assertIn(term, release.license_documents())
            self.assertTrue((release.ROOT / term).read_text(encoding='utf-8').startswith('# PolyForm'))
        manifest = (release.ROOT / 'Cargo.toml').read_text(encoding='utf-8')
        self.assertIn('license-file = "LICENSE"', manifest)
        self.assertIn(f'homepage = "{homepage}"', manifest)
        self.assertIn('authors = ["Andersen"]', manifest)
        rc = (release.ROOT / 'assets/windows/app.rc').read_text(encoding='utf-8')
        self.assertIn('#define OWL_TITLE "Owl"', rc)
        self.assertIn('#define OWL_TITLE "Owl 开发版"', rc)
        self.assertIn('#include <owl_version.rc>', rc)
        # 产品入口与 Tauri 库是不同 Cargo 包。最终 exe 缺少 v6 时不能加载 TaskDialogIndirect。
        self.assertIn('1 24 "assets/windows/app.manifest"', rc)
        from xml.etree import ElementTree
        app = ElementTree.parse(release.ROOT / 'assets/windows/app.manifest')
        dependency = app.find('.//{*}assemblyIdentity[@name="Microsoft.Windows.Common-Controls"]')
        self.assertIsNotNone(dependency)
        self.assertEqual(dependency.get('version'), '6.0.0.0')
        self.assertIn('PerMonitorV2', app.findtext('.//{*}dpiAwareness'))
        self.assertIn(homepage, rc)
        rc = (release.ROOT / 'assets/windows/owl_version.rc').read_text(encoding='utf-8')
        self.assertIn(f'VALUE "CompanyName", "{owner}', rc)
        self.assertIn(f'VALUE "LegalCopyright", "Copyright 2026 {owner}', rc)
        self.assertIn('VALUE "OriginalFilename", OWL_TITLE ".exe', rc)

    def test_single_release_cli(self):
        """直接调用流水线的命令行入口，默认版本和两平台文件名必须一致。"""
        command = [sys.executable, str(release.ROOT / 'scripts/release.py')]
        version = release.project_version()
        actual = subprocess.check_output([*command, 'metadata', '--tag', 'v' + version], text=True)
        self.assertEqual(actual.strip(), version)
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for suffix in ('macos-arm64.zip', 'windows-x64.zip', 'macos-arm64.dmg', 'windows-x64-setup.exe'):
                path = root / f'Owl-v{version}-{suffix}'
                path.write_bytes(suffix.encode())
                release.write_digest(path)
            subprocess.run([*command, 'checksums', '--directory', folder], check=True)
            self.assertEqual(len((root / 'SHA256SUMS.txt').read_text().splitlines()), 4)

    def test_tag_must_match_package_version(self):
        """允许无标签检查与精确版本标签，拒绝错误版本和缺少 v 前缀。"""
        release.check_tag('0.4.0', '')
        release.check_tag('0.4.0', 'v0.4.0')
        release.check_tag('0.4.1-rc.1', 'v0.4.1-rc.1')
        for tag in ['v0.4.1', '0.4.0', 'v0.4.0/invalid']:
            with self.assertRaises(ValueError):
                release.check_tag('0.4.0', tag)

    def test_macos_binary_requires_arm64_and_deployment_target_13(self):
        """允许 macOS 13 ARM64 可执行文件，拒绝错误架构、版本与损坏的载入命令。"""
        def macho(cpu, commands, count=1, filetype=2):
            """生成仅含 Mach-O 头和指定载入命令的隔离测试输入。"""
            return struct.pack('<IiiIIIII', 0xFEEDFACF, cpu, 0, filetype, count,
                               len(commands), 0, 0) + commands

        def build_version(platform, version):
            """生成不含工具条目的 LC_BUILD_VERSION。"""
            return struct.pack('<IIIIII', 0x32, 24, platform, version, 0, 0)

        arm64 = 0x0100000C
        good = build_version(1, 13 << 16)
        legacy = struct.pack('<IIII', 0x24, 16, 13 << 16, 0)
        with tempfile.TemporaryDirectory() as temporary:
            binary = Path(temporary) / 'owl'
            for command in [good, legacy]:
                binary.write_bytes(macho(arm64, command))
                release.verify_binary(binary, 'macos-arm64')
            for fixture in [
                macho(0x01000007, good),  # Intel
                macho(arm64, good, filetype=6),  # 动态库
                macho(arm64, build_version(1, 11 << 16)),
                macho(arm64, build_version(1, (13 << 16) | (1 << 8))),
                macho(arm64, build_version(1, 15 << 16)),
                macho(arm64, build_version(2, 13 << 16)),  # iOS
                macho(arm64, b'', count=0),
                macho(arm64, struct.pack('<II', 0x32, 24)),
                macho(arm64, good + good, count=2),
                b'\xcf\xfa\xed\xfe\x0c\x00\x00\x01',
            ]:
                binary.write_bytes(fixture)
                with self.assertRaises(ValueError):
                    release.verify_binary(binary, 'macos-arm64')

    def test_macos_skip_build_rejects_wrong_version_before_writing_bundle(self):
        """复用旧二进制时，最低版本不符会在创建或覆盖应用包之前失败。"""
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            command = struct.pack('<IIIIII', 0x32, 24, 1, 15 << 16, 0, 0)
            header = struct.pack('<IiiIIIII', 0xFEEDFACF, 0x0100000C, 0, 2, 1,
                                 len(command), 0, 0)
            (directory / 'owl').write_bytes(header + command)
            result = subprocess.run(
                [sys.executable, str(release.ROOT / 'scripts/package_macos.py'),
                 '--release', '--skip-build', '--binary-dir', str(directory)],
                # Windows 默认标准错误编码可能无法表示中文，显式统一子进程编码。
                env={**os.environ, 'PYTHONIOENCODING': 'utf-8'},
                capture_output=True, text=True, encoding='utf-8',
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('最低部署版本必须为 13.0', result.stderr)
            self.assertFalse((directory / 'Owl.app').exists())

    def test_windows_archive_includes_runtime_and_documents(self):
        """归档包含应用、运行库与许可文档，并拒绝将 x86 程序标为 x64。"""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            binary_dir = root / 'release'
            binary_dir.mkdir()
            header = bytearray(64)
            header[:2] = b'MZ'
            struct.pack_into('<I', header, 60, 64)
            binary = binary_dir / 'owl.exe'
            binary.write_bytes(header + b'PE\0\0\x64\x86' + f'owl-build/official/{release.project_version()}/end'.encode())
            with self.assertRaisesRegex(ValueError, '身份或版本'):
                release.verify_identity(binary, release.DEVELOPMENT)
            runtime = root / 'redist/x64/Microsoft.VC143.CRT'
            runtime.mkdir(parents=True)
            for name in ['msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll']:
                (runtime / name).write_bytes(b'fixture-runtime')
            with patch.dict(os.environ, {'VCToolsRedistDir': str(root / 'redist')}):
                archive = release.package('windows-x64', '0.4.0', binary_dir, root / 'dist')
                with zipfile.ZipFile(archive) as bundle:
                    names = {Path(name).name for name in bundle.namelist()
                             if name.count('/') == 1}
                    self.assertEqual(names, {'Owl.exe', 'LICENSE', 'NOTICE', 'README.md',
                                             'COMMERCIAL.md', 'TRADEMARK.md', 'THIRD_PARTY_LICENSES.txt', 'THIRD_PARTY_SOURCES.md',
                                             'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'})
                    self.assertEqual(bundle.read('Owl-v0.4.0-windows-x64/Owl.exe'), binary.read_bytes())
                    self.assert_vendor_documents(bundle, 'Owl-v0.4.0-windows-x64')
                previous = archive.read_bytes()
                with patch.object(release.size_budget, 'check', side_effect=ValueError('预算')):
                    with self.assertRaisesRegex(ValueError, '预算'):
                        release.package('windows-x64', '0.4.0', binary_dir, root / 'dist')
                self.assertEqual(archive.read_bytes(), previous)
                self.assertFalse(archive.with_suffix('.tmp').exists())
                (runtime / 'vcruntime140.dll').unlink()
                with self.assertRaises(ValueError):
                    release.windows_runtime()
            binary.write_bytes(header + b'PE\0\0\x4c\x01')
            with self.assertRaises(ValueError):
                release.verify_binary(binary, 'windows-x64')
            with self.assertRaises(ValueError):
                release.verify_binary(binary, 'macos-arm64')

    def test_macos_archive_includes_vendor_documents(self):
        """macOS 打包暂存与归档均包含 NOTICE 引用的上游许可和补丁说明。"""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            binary_dir = root / 'release'
            binary_dir.mkdir()
            command = struct.pack('<IIIIII', 0x32, 24, 1, 13 << 16, 0, 0)
            header = struct.pack('<IiiIIIII', 0xFEEDFACF, 0x0100000C, 0, 2, 1,
                                 len(command), 0, 0)
            (binary_dir / 'owl').write_bytes(header + command + f'owl-build/official/{release.project_version()}/end'.encode())

            def fake_run(command, **kwargs):
                """模拟应用包和 ditto 归档，验证真实打包函数提供的暂存内容。"""
                if command[0] == sys.executable:
                    app = Path(command[-1]) / 'Owl.app/Contents/MacOS/owl'
                    app.parent.mkdir(parents=True)
                    app.write_bytes(b'macos-fixture')
                    release.copy_license_documents(app.parents[1] / 'Resources')
                elif command[0] == 'ditto':
                    staging, target = Path(command[-2]), Path(command[-1])
                    with zipfile.ZipFile(target, 'w') as bundle:
                        for path in staging.rglob('*'):
                            if path.is_file():
                                bundle.write(path, f'{staging.name}/{path.relative_to(staging).as_posix()}')
                else:
                    self.fail(f'意外的打包命令：{command}')

            with patch.object(release, 'project_version', return_value=release.project_version()), patch.object(release.subprocess, 'run', side_effect=fake_run):
                archive = release.package('macos-arm64', '0.4.0', binary_dir, root / 'dist')
            with zipfile.ZipFile(archive) as bundle:
                self.assertEqual(bundle.read('Owl-v0.4.0-macos-arm64/Owl.app/Contents/MacOS/owl'),
                                 b'macos-fixture')
                self.assert_vendor_documents(bundle, 'Owl-v0.4.0-macos-arm64')
                self.assert_vendor_documents(bundle, 'Owl-v0.4.0-macos-arm64/Owl.app/Contents/Resources')

    def test_checksums_require_both_platforms(self):
        """只有同版本的完整双平台成品可生成校验清单，内容与真实文件摘要一致。"""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            windows = root / 'Owl-v0.4.0-windows-x64.zip'
            windows.write_bytes(b'windows-fixture')
            with self.assertRaises(ValueError):
                release.write_checksums(root, '0.4.0')
            macos = root / 'Owl-v0.4.0-macos-arm64.zip'
            macos.write_bytes(b'macos-fixture')
            with self.assertRaises(ValueError):
                release.write_checksums(root, '0.4.0')
            dmg = root / 'Owl-v0.4.0-macos-arm64.dmg'
            setup = root / 'Owl-v0.4.0-windows-x64-setup.exe'
            dmg.write_bytes(b'dmg')
            setup.write_bytes(b'setup')
            packages = sorted([macos, windows, dmg, setup])
            for path in packages:
                release.write_digest(path)
            release.write_checksums(root, '0.4.0')
            expected = ''.join(f'{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n'
                               for path in packages)
            self.assertEqual((root / 'SHA256SUMS.txt').read_text(), expected)
            (root / 'Owl-v0.3.0-windows-x64.zip').write_bytes(b'old-version')
            with self.assertRaises(ValueError):
                release.write_checksums(root, '0.4.0')


if __name__ == '__main__':
    unittest.main()
