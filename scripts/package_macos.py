#!/usr/bin/env python3
"""组装 macOS 应用并校验签名。每次从空目录生成，防止旧资源混入。

原始构建脚本 Copyright 2026 Andersen，Apache-2.0。Owl 保留签名策略并重写应用组装。

@author Andersen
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
from compile_release import release_environment
from release import (OFFICIAL, DEVELOPMENT, PRODUCTS, ROOT, MACOS_MIN_VERSION,
                     copy_license_documents, project_version, verify_binary, verify_identity)


def signing_args(root, identifier, official=False):
    """优先使用显式签名身份，其次验证本机固定证书，未配置时才使用临时签名。"""
    identity = os.getenv('OWL_MACOS_SIGN_IDENTITY', '').strip()
    if identity:
        if not re.fullmatch(r'[A-Fa-f0-9]{40}', identity):
            raise ValueError('请提供 Apple 签名身份的 40 位证书指纹')
        return ['--sign', identity, '--options', 'runtime', '--timestamp']
    if not os.environ.get('CI') and (root / '.git').exists():
        # 正式版和开发版优先使用本机固定的签名证书。
        keys = ['owl.macosSigningCertificate']
        if official:
            keys.insert(0, 'owl.officialSigningCertificate')
        for key in keys:
            result = subprocess.run(['git', 'config', '--local', '--get', key],
                                    cwd=root, text=True, capture_output=True)
            if result.returncode == 1:
                continue
            result.check_returncode()
            pin = result.stdout.strip()
            if not re.fullmatch(r'[A-Fa-f0-9]{40}', pin) or not re.fullmatch(r'[a-zA-Z0-9.-]+', identifier):
                raise ValueError('本机签名配置无效')
            rule = f'=designated => identifier "{identifier}" and certificate leaf = H"{pin}"'
            return ['--sign', pin, '--requirements', rule, '--timestamp=none']
    return ['--sign', '-']


def bundle_metadata(product, name, identifier, icon, preview_env=None):
    """从编译身份和包版本生成应用属性，只有验收包附带目录变量。"""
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


def sign(app, root, identifier, official=False):
    """对完整应用签名并核对本地证书的指定要求。"""
    args = signing_args(root, identifier, official)
    subprocess.run(['/usr/bin/codesign', '--force', *args, str(app)], check=True)
    if '--requirements' in args:
        requirement = args[args.index('--requirements') + 1].partition('=> ')[2]
        subprocess.run(['/usr/bin/codesign', '--verify', '-R', '=' + requirement, str(app)], check=True)
    subprocess.run(['/usr/bin/codesign', '--verify', '--deep', '--strict', str(app)], check=True)


def assemble(product, directory, preview, output=None):
    """校验二进制后在目标卷签名和替换，开发包可复用既有安装位置。"""
    binary = directory / product.binary
    verify_binary(binary, 'macos-arm64')
    verify_identity(binary, product)
    name = product.name + (' 验收' if preview else '')
    identifier = product.preview_id if preview else product.identifier
    directory = output or directory
    directory.mkdir(parents=True, exist_ok=True)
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
        signing_root = product.root
        if not os.environ.get('CI') and os.environ.get('OWL_LOCAL_SIGNING_REPO'):
            signing_root = Path(os.environ['OWL_LOCAL_SIGNING_REPO'])
            if not (signing_root / '.git').exists():
                raise ValueError('本地签名配置仓库不可用')
        sign(app, signing_root, identifier, True)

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
    """根据命令行指定的构建身份组织本机应用包。"""
    parser = argparse.ArgumentParser(description=__doc__)
    identities = {**PRODUCTS, 'development': DEVELOPMENT}
    parser.add_argument('--identity', choices=identities, default=product.identity)
    parser.add_argument('--release', action='store_true')
    parser.add_argument('--skip-build', action='store_true')
    parser.add_argument('--preview', action='store_true', help='使用独立验收应用标识')
    parser.add_argument('--binary-dir', type=Path, help='指定已有二进制的目录')
    args = parser.parse_args()
    product = identities[args.identity]
    if (product == DEVELOPMENT and args.release) or (product.identity == 'official' and not args.release):
        parser.error('开发身份仅用于调试，正式身份仅用于发行构建')
    if args.binary_dir and not args.skip_build:
        parser.error('--binary-dir 必须与 --skip-build 一起使用')
    profile = 'release' if args.release else 'debug'
    directory = args.binary_dir.resolve() if args.binary_dir else product.root / 'target' / profile
    if not args.skip_build:
        command = ['cargo', 'build', '--locked', '-p', product.binary, *product.features]
        if args.release:
            command.append('--release')
        subprocess.run(command, cwd=product.root, check=True,
                       env=dict(release_environment(os.environ) if args.release else os.environ,
                                MACOSX_DEPLOYMENT_TARGET=MACOS_MIN_VERSION))
    print(assemble(product, directory, args.preview))


if __name__ == '__main__':
    main()
