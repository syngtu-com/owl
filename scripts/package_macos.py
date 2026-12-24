#!/usr/bin/env python3
"""组装 macOS 应用并校验签名。每次从空目录生成，防止旧资源混入。

原始构建脚本 Copyright 2026 Andersen，Apache-2.0。Owl 保留签名策略并重写应用组装。
"""
import argparse
import hashlib
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tempfile
from release import OFFICIAL, ROOT, MACOS_MIN_VERSION, copy_license_documents, project_version, verify_binary


def signing_args(root, identifier):
    # Apple identity is explicit. A local self-signed pin is machine-only,
    # never inherited from a release branch, archive, or global git config.
    identity = os.getenv('OWL_MACOS_SIGN_IDENTITY', '').strip()
    if identity:
        if not re.fullmatch(r'[A-Fa-f0-9]{40}', identity):
            raise ValueError('请提供 Apple 签名身份的 40 位证书指纹')
        return ['--sign', identity, '--options', 'runtime', '--timestamp']
    if not os.environ.get('CI') and (root / '.git').exists():
        result = subprocess.run(['git', 'config', '--local', '--get', 'owl.macosSigningCertificate'],
                                cwd=root, text=True, capture_output=True)
        if result.returncode != 1:
            result.check_returncode()
            pin = result.stdout.strip()
            if not re.fullmatch(r'[A-Fa-f0-9]{40}', pin) or not re.fullmatch(r'[a-zA-Z0-9.-]+', identifier):
                raise ValueError('本机签名配置无效')
            rule = f'=designated => identifier "{identifier}" and certificate leaf = H"{pin}"'
            return ['--sign', pin, '--requirements', rule, '--timestamp=none']
    return ['--sign', '-']


def bundle_metadata(product, name, identifier, icon, preview_env=None):
    version = project_version(product)
    info = dict(
        CFBundleName=name, CFBundleDisplayName=name, CFBundleIdentifier=identifier,
        CFBundleExecutable=product.binary, CFBundlePackageType='APPL',
        CFBundleShortVersionString=version.partition('-')[0], CFBundleVersion=version,
        CFBundleIconFile=icon, CFBundleDevelopmentRegion='zh_CN', CFBundleLocalizations=['zh_CN'],
        LSMinimumSystemVersion=MACOS_MIN_VERSION, NSHighResolutionCapable=True,
        NSPrincipalClass='NSApplication', NSSupportsAutomaticGraphicsSwitching=True,
        NSHumanReadableCopyright='© 2026 四川方寸星图科技有限公司',
    )
    if preview_env is not None:
        info['LSEnvironment'] = preview_env
    return info


def sign(app, root, identifier):
    args = signing_args(root, identifier)
    subprocess.run(['/usr/bin/codesign', '--force', *args, str(app)], check=True)
    if '--requirements' in args:
        requirement = args[args.index('--requirements') + 1].partition('=> ')[2]
        subprocess.run(['/usr/bin/codesign', '--verify', '-R', '=' + requirement, str(app)], check=True)
    subprocess.run(['/usr/bin/codesign', '--verify', '--deep', '--strict', str(app)], check=True)


def assemble(product, directory, preview):
    binary = directory / product.binary
    verify_binary(binary, 'macos-arm64')
    name = product.name + (' 验收' if preview else '')
    identifier = product.preview_id if preview else product.identifier
    destination = directory / (name + '.app')
    previous_info = destination / 'Contents/Info.plist'
    environment = None
    previous = {}
    if destination.is_symlink():
        raise ValueError(f'拒绝覆盖应用链接 {destination}')
    if destination.exists():
        if not previous_info.is_file():
            raise ValueError(f'拒绝替换未知应用目录 {destination}')
        previous = plistlib.loads(previous_info.read_bytes())
        if previous.get('CFBundleIdentifier') != identifier:
            raise ValueError(f'应用标识不匹配 {destination}')
    if preview:
        environment = previous.get('LSEnvironment', {})
        environment.setdefault(product.data_env, str(directory / 'preview-data'))

    # 同一卷内先完成签名，再切换应用。签名失败时保留原包及验收环境。
    with tempfile.TemporaryDirectory(dir=directory, prefix='.owl-bundle-') as staging:
        app = Path(staging) / destination.name
        contents = app / 'Contents'
        resources = contents / 'Resources'
        (resources / 'zh_CN.lproj').mkdir(parents=True)
        (contents / 'MacOS').mkdir()
        shutil.copy2(binary, contents / 'MacOS' / product.binary)
        icon = (ROOT / 'assets/Owl.icns').read_bytes()
        filename = f'Owl-{hashlib.sha256(icon).hexdigest()[:12]}.icns'
        (resources / filename).write_bytes(icon)
        copy_license_documents(resources, product)
        info = bundle_metadata(product, name, identifier, filename, environment)
        (contents / 'Info.plist').write_bytes(plistlib.dumps(info))
        sign(app, product.root, identifier)

        backup = Path(staging) / 'previous.app'
        if destination.exists():
            destination.rename(backup)
        try:
            app.rename(destination)
        except OSError:
            if backup.exists():
                backup.rename(destination)
            raise
    return destination


def main(product=OFFICIAL):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--release', action='store_true')
    parser.add_argument('--skip-build', action='store_true')
    parser.add_argument('--preview', action='store_true', help='使用独立验收应用标识')
    parser.add_argument('--binary-dir', type=Path, help='指定已有二进制的目录')
    args = parser.parse_args()
    if args.binary_dir and not args.skip_build:
        parser.error('--binary-dir 必须与 --skip-build 一起使用')
    profile = 'release' if args.release else 'debug'
    directory = args.binary_dir.resolve() if args.binary_dir else product.root / 'target' / profile
    if not args.skip_build:
        command = ['cargo', 'build', '--locked', '-p', product.binary]
        if args.release:
            command.append('--release')
        subprocess.run(command, cwd=product.root, check=True,
                       env=dict(os.environ, MACOSX_DEPLOYMENT_TARGET=MACOS_MIN_VERSION))
    print(assemble(product, directory, args.preview))


if __name__ == '__main__':
    main()
