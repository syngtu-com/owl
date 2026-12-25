#!/usr/bin/env python3
"""校验发布版本、打包平台成品并汇总 SHA-256；不执行 Git 推送或远程发布。

原始构建脚本 Copyright 2026 Andersen，Apache-2.0。Owl 已修改归档与校验流程。

@author Andersen
"""
import argparse
from dataclasses import dataclass
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

import licenses
import installers
import size_budget

try:
    import tomllib
except ImportError:
    # macOS 系统 Python 3.9 没有 TOML 解析器，可复用本机 Cargo。
    tomllib = None

# 所有输入均相对仓库定位，发布产物统一放在被 Git 忽略的 target/dist。
ROOT = Path(__file__).resolve().parent.parent
# 所有 macOS 成品使用一致的最低系统版本；版本编码遵循 Mach-O 的 X.Y.Z 格式。
MACOS_MIN_VERSION = '13.0'
# 部署版本在 Mach-O 中的整数表示。
MACOS_MIN_VERSION_ENCODED = 13 << 16


@dataclass(frozen=True)
class Distribution:
    """同一程序的不同数据身份，必须与编译结果一致。"""
    # 可独立构建的客户端仓库路径。
    root: Path
    # 应用包名称及分发目录的命名依据。
    name: str
    # Cargo 生成的程序名，不含平台扩展名。
    binary: str
    # 与应用绑定的系统凭据域。
    identifier: str
    # 临时验收应用使用的独立标识。
    preview_id: str
    # 允许用户指定初始存储位置的环境变量名。
    data_env: str
    # 编译模式标识，打包时必须与可执行文件内的标识一致。
    identity: str

    @property
    def slug(self):
        """使用去空格的产品名构造稳定归档前缀。"""
        return self.name.replace(' ', '')

    def sources(self):
        """按归档相对路径列出随包声明和第三方材料。"""
        return {name: self.root / name for name in license_documents()}


# 沿用正式安装的应用名称和凭据域。
OFFICIAL = Distribution(ROOT, 'Owl', 'owl', 'com.owl.desktop', 'com.owl.native-preview',
                        'OWL_DATA_DIR', 'official')
# 固定调试身份，只允许本地启动。
DEVELOPMENT = Distribution(ROOT, 'Owl 开发版', 'owl', 'com.owl.desktop.development',
                           'com.owl.desktop.development', 'OWL_DEVELOPMENT_DATA_DIR', identity='development')


def source_paths(env):
    """列出源码、用户主目录与依赖缓存。后列的具体目录优先于更宽泛的路径。"""
    home = Path.home()
    return (
        (home, '/build/home'),
        (Path(env.get('RUSTUP_HOME') or home / '.rustup'), '/build/toolchain'),
        (Path(env.get('CARGO_HOME') or home / '.cargo'), '/build/cargo'),
        (ROOT, '/build/owl'),
    )


def verify_build_paths(data):
    """拒绝发行程序携带本机源码、依赖缓存或用户目录。兼容两种路径分隔符及宽字符。"""
    for path, _ in source_paths(os.environ):
        for root in {path.absolute(), path.resolve()}:
            if root.parent == root:
                continue
            for prefix in {str(root) + os.sep, root.as_posix() + '/'}:
                if prefix.encode() in data or prefix.encode('utf-16le') in data:
                    raise ValueError('发行程序包含本机构建路径，请使用 scripts/build.py 重新构建')


def verify_identity(binary, product):
    """跨平台检查编译时身份，避免将隔离版或旧二进制放进正式包。"""
    marker = f'owl-build/{product.identity}/{project_version(product)}/end'.encode()
    if marker not in binary.read_bytes():
        raise ValueError(f'程序身份或版本不匹配，请重新构建 {product.name}')


def verify_macos_binary(stream):
    """校验 ARM64 可执行文件及其 Mach-O 最低系统版本，拒绝未知或不一致的输入。"""
    header = stream.read(32)
    if len(header) != 32:
        raise ValueError('macOS 打包输入不是完整的 arm64 Mach-O 可执行文件')
    magic, cpu, _, filetype, count, commands_size, _, _ = struct.unpack('<IiiIIIII', header)
    if magic != 0xFEEDFACF or cpu != 0x0100000C or filetype != 2:
        raise ValueError('macOS 打包输入必须是 arm64 Mach-O 可执行文件')
    # 仅解析载入命令，限制读取长度并检查文件边界，避免损坏文件导致虚假通过。
    stream.seek(0, os.SEEK_END)
    if commands_size > 16 * 1024 * 1024 or commands_size > stream.tell() - 32:
        raise ValueError('macOS 可执行文件的载入命令不完整')
    stream.seek(32)
    commands = stream.read(commands_size)
    offset = 0
    versions = []
    for _ in range(count):
        if offset + 8 > len(commands):
            raise ValueError('macOS 可执行文件的载入命令不完整')
        command, length = struct.unpack_from('<II', commands, offset)
        if length < 8 or length % 8 or offset + length > len(commands):
            raise ValueError('macOS 可执行文件的载入命令无效')
        if command == 0x32:  # LC_BUILD_VERSION：platform 1 表示 macOS。
            if length < 24:
                raise ValueError('macOS 可执行文件的版本信息不完整')
            platform, minimum = struct.unpack_from('<II', commands, offset + 8)
            if platform != 1:
                raise ValueError('macOS 可执行文件的平台版本信息不匹配')
            versions.append(minimum)
        elif command == 0x24:  # 旧版 LC_VERSION_MIN_MACOSX。
            if length < 16:
                raise ValueError('macOS 可执行文件的版本信息不完整')
            versions.append(struct.unpack_from('<I', commands, offset + 8)[0])
        offset += length
    if offset != len(commands) or versions != [MACOS_MIN_VERSION_ENCODED]:
        raise ValueError(f'macOS 可执行文件的最低部署版本必须为 {MACOS_MIN_VERSION}；请重新构建')


def project_version(product=OFFICIAL):
    """读取 Cargo 包版本；Python 3.11 以前复用 Cargo，无需额外 Python 依赖。"""
    if tomllib is not None:
        manifest = tomllib.loads((product.root / 'Cargo.toml').read_text(encoding='utf-8'))
        return (manifest.get('workspace', {}).get('package') or manifest['package'])['version']
    metadata = json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--locked', '--offline', '--no-deps', '--format-version', '1'],
        cwd=product.root, text=True,
    ))
    return next(package['version'] for package in metadata['packages']
                if package['name'] == product.binary)


def check_tag(version, tag):
    """阻止标签与实际应用版本不一致的发布，空标签用于日常构建。"""
    if tag and tag != f'v{version}':
        raise ValueError(f'标签 {tag} 与 Cargo.toml 版本 v{version} 不一致')


def verify_binary(binary, platform):
    """校验可执行文件架构及 macOS 部署版本，防止发布错误的平台成品。"""
    with binary.open('rb') as stream:
        if platform == 'windows-x64':
            header = stream.read(64)
            if len(header) != 64 or header[:2] != b'MZ':
                raise ValueError('Windows 打包输入不是 PE 可执行文件')
            stream.seek(struct.unpack_from('<I', header, 60)[0])
            pe = stream.read(6)
            if pe != b'PE\0\0\x64\x86':
                raise ValueError('Windows 打包输入必须是 x64 可执行文件')
        elif platform == 'macos-arm64':
            verify_macos_binary(stream)
        else:
            raise ValueError(f'不支持的打包平台：{platform}')


def windows_runtime():
    """查找 MSVC x64 可再分发运行库；缺失时拒绝生成依赖不完整的便携包。"""
    redist = os.environ.get('VCToolsRedistDir')
    if not redist:
        raise ValueError('请在 Visual Studio x64 开发环境中打包，缺少 VCToolsRedistDir')
    candidates = sorted((Path(redist) / 'x64').glob('Microsoft.VC*.CRT'))
    if not candidates:
        raise ValueError('未找到 MSVC x64 CRT 可再分发目录')
    runtime = candidates[-1]
    for name in ['msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll']:
        if not (runtime / name).is_file():
            raise ValueError(f'MSVC 运行库缺少 {name}')
    return runtime


def license_documents():
    """枚举两种许可和随包第三方材料，生成清单校验失败时停止。"""
    return (
        'COMMERCIAL.md', 'THIRD_PARTY_SOURCES.md', *licenses.verify(ROOT),
        'LICENSE', 'NOTICE', 'TRADEMARK.md', *licenses.TERMS,
        'assets/providers/LICENSE',
        licenses.APACHE,
        'vendor/gpui_platform_macos/LICENSE-APACHE',
        'vendor/gpui_platform_macos/PATCHES.md',
        'vendor/core-text/COPYRIGHT',
        'vendor/core-text/LICENSE-APACHE',
        'vendor/core-text/LICENSE-MIT',
        'vendor/core-text/PATCHES.md',
    )


def copy_license_documents(destination, product=OFFICIAL):
    """分发包和 macOS 独立应用保留相同的声明和随附文档。"""
    for document, source in product.sources().items():
        output = destination / document
        output.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, output)


def verify_archive(path, name, platform, product=OFFICIAL):
    """逐字节核对归档根目录及应用资源中的随附文档。"""
    prefixes = [name]
    if platform == 'macos-arm64':
        prefixes.append(f'{name}/{product.name}.app/Contents/Resources')
    with zipfile.ZipFile(path) as bundle:
        entries = set(bundle.namelist())
        for document, source in product.sources().items():
            original = source.read_bytes()
            for prefix in prefixes:
                entry = f'{prefix}/{document}'
                if not original.strip() or entry not in entries or bundle.read(entry) != original:
                    raise ValueError(f'发布包文档缺失或内容不一致 {entry}')


def windows_archive(product, binary, folder, draft):
    """Windows 包直接从已审核的输入写入，临时目录只存放说明文件。"""
    files = {file.relative_to(folder).as_posix(): file for file in folder.rglob('*') if file.is_file()}
    files[product.name + '.exe'] = binary
    for dll in windows_runtime().glob('*.dll'):
        files[dll.name] = dll
    with zipfile.ZipFile(draft, 'w', compression=zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for name in sorted(files):
            archive.write(files[name], f'{folder.name}/{name}')


def macos_archive(product, binary, folder, draft):
    """保留应用签名和执行权限，排除本机扩展属性、资源分支与访问控制列表。"""
    work = folder.parent / 'build'
    work.mkdir()
    shutil.copy2(binary, work / product.binary)
    packager = product.root / 'scripts/package_macos.py'
    subprocess.run([sys.executable, str(packager), '--release', '--skip-build',
                    '--binary-dir', str(work)], check=True)
    app = work / (product.name + '.app')
    app.rename(folder / app.name)
    subprocess.run(['ditto', '-c', '-k', '--keepParent', '--norsrc', '--noextattr', '--noacl',
                    '--zlibCompressionLevel', '9', str(folder), str(draft)], check=True)


def package(platform, version, binary_dir, output_dir, product=OFFICIAL, revision=None):
    """先校验二进制，再生成临时归档。许可检查和体积检查通过后才替换本机成品。"""
    if product != OFFICIAL:
        raise ValueError('只允许打包正式版 Owl')
    binary = binary_dir / (product.binary + ('.exe' if platform == 'windows-x64' else ''))
    verify_binary(binary, platform)
    verify_identity(binary, product)
    verify_build_paths(binary.read_bytes())
    if revision is not None:
        if not re.fullmatch('[a-f0-9]{40}', revision):
            raise ValueError('需要完整的公开提交 SHA')
        for command, expected in [(['rev-parse', 'HEAD'], revision), (['status', '--porcelain'], '')]:
            if subprocess.check_output(['git', *command], cwd=product.root, text=True).strip() != expected:
                raise ValueError('源码版本不一致或工作树不干净')
    writer = {'macos-arm64': macos_archive, 'windows-x64': windows_archive}[platform]
    output_dir.mkdir(parents=True, exist_ok=True)
    archive = output_dir / f'{product.slug}-v{version}-{platform}.zip'
    with tempfile.TemporaryDirectory(prefix='owl-release-') as workspace:
        folder = Path(workspace) / archive.stem
        (folder / 'assets').mkdir(parents=True)
        copy_license_documents(folder, product)
        if revision:
            (folder / 'source.rev').write_text(revision + '\n', encoding='ascii')
        shutil.copy2(product.root / 'DISTRIBUTION.md', folder / 'README.md')
        shutil.copy2(ROOT / 'assets/owl.png', folder / 'assets/owl.png')
        draft = archive.with_suffix('.tmp')
        try:
            writer(product, binary, folder, draft)
            verify_archive(draft, folder.name, platform, product)
            size_budget.check(draft, folder.name, product, platform)
            draft.replace(archive)
        finally:
            draft.unlink(missing_ok=True)
    return archive


def archive_hash(path):
    """从最终归档计算下载校验用的 SHA-256 十六进制摘要。"""
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        while block := stream.read(1024 * 1024):
            digest.update(block)
    return digest.hexdigest()


def write_digest(path):
    """以标准的 SHA-256 和文件名格式写入单项摘要，所有系统使用 LF。"""
    line = f'{archive_hash(path)}  {path.name}\n'.encode('ascii')
    path.with_name(path.name + '.sha256').write_bytes(line)


def native_package(archive, platform, version, smoke=False):
    """从本次生成的 ZIP 派生原生包，为二者生成独立校验文件。"""
    native = installers.build(archive, platform, version, smoke)
    for path in (archive, native):
        write_digest(path)
    return native


def write_checksums(directory, version, product=OFFICIAL):
    """汇总两个平台的四个构建结果，核对原始单项摘要，禁止覆盖错误摘要。"""
    suffixes = ('macos-arm64.zip', 'windows-x64.zip', 'macos-arm64.dmg', 'windows-x64-setup.exe')
    names = {f'{product.slug}-v{version}-{suffix}' for suffix in suffixes}
    expected = names | {name + '.sha256' for name in names}
    actual = {p.name for p in directory.iterdir()} - {'SHA256SUMS.txt'}
    if actual != expected or any(p.is_symlink() or not p.is_file() for p in directory.iterdir()):
        raise ValueError(f'发布包缺少 {sorted(expected - actual)}，额外包含 {sorted(actual - expected)}')
    lines = []
    for name in sorted(names):
        line = f'{archive_hash(directory / name)}  {name}\n'.encode('ascii')
        if (directory / (name + '.sha256')).read_bytes() != line:
            raise ValueError(f'平台摘要不一致 {name}')
        lines.append(line)
    (directory / 'SHA256SUMS.txt').write_bytes(b''.join(lines))


def main():
    """提供 Actions 和本地打包共用的版本、归档与校验清单命令。"""
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    metadata = commands.add_parser('metadata')
    metadata.add_argument('--tag', default='')
    metadata.add_argument('--github-output', type=Path)
    archive = commands.add_parser('package')
    archive.add_argument('--revision')
    archive.add_argument('--smoke-installer', action='store_true')
    archive.add_argument('--platform', choices=['windows-x64', 'macos-arm64'], required=True)
    archive.add_argument('--binary-dir', type=Path, default=ROOT / 'target/release')
    archive.add_argument('--output-dir', type=Path, default=ROOT / 'target/dist')
    checksums = commands.add_parser('checksums')
    checksums.add_argument('--directory', type=Path, default=ROOT / 'target/dist')
    args = parser.parse_args()
    version = project_version()
    if args.command == 'metadata':
        check_tag(version, args.tag)
        if args.github_output:
            with args.github_output.open('a', encoding='utf-8') as output:
                output.write(f'version={version}\n')
        print(version)
    elif args.command == 'package':
        path = package(args.platform, version, args.binary_dir.resolve(), args.output_dir.resolve(), revision=args.revision)
        print(path, native_package(path, args.platform, version, args.smoke_installer))
    else:
        write_checksums(args.directory, version)


if __name__ == '__main__':
    main()
