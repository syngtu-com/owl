"""从同一平台已经验收的 ZIP 制作原生安装程序，不从本机其他目录采集文件。

@author Andersen
"""
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile


def compare(payload, installed):
    """逐文件比对安装结果和原始程序、许可、图标及提交记录。"""
    for path in payload.rglob('*'):
        if path.is_file():
            other = installed / path.relative_to(payload)
            if other.is_symlink() or other.read_bytes() != path.read_bytes():
                raise ValueError(f'安装内容不匹配 {path.name}')


def disk_image(payload, output):
    """构建带应用程序快捷入口的只读镜像，再挂载核对签名和内容。"""
    (payload / 'Applications').symlink_to('/Applications', target_is_directory=True)
    subprocess.run(['hdiutil', 'create', '-quiet', '-volname', 'Owl', '-format', 'UDZO',
                    '-fs', 'HFS+', '-srcfolder', payload, output], check=True)
    # 挂载点与构建临时目录分离，卸载失败时禁止递归清理挂载卷。
    mount = Path(tempfile.mkdtemp(prefix='owl-volume-'))
    try:
        subprocess.run(['hdiutil', 'attach', '-quiet', '-readonly', '-nobrowse', '-noautoopen',
                        '-mountpoint', mount, output], check=True)
        try:
            compare(payload, mount)
            subprocess.run(['codesign', '--verify', '--deep', '--strict', mount / 'Owl.app'], check=True)
        finally:
            subprocess.run(['hdiutil', 'detach', '-quiet', mount], check=True)
    finally:
        if mount.is_dir() and not mount.is_mount():
            mount.rmdir()


def runtime_inventory(payload, version):
    """仅给安装版记录顶层 MSVC 文件，便携包和用户文件不参与旧版清理。"""
    files = {}
    for path in payload.iterdir():
        name = path.name.lower()
        if not re.fullmatch(r'(msvcp|vcruntime|concrt|vccorlib|vcomp)[0-9][0-9a-z_]*\.dll', name):
            continue
        if path.is_symlink() or not path.is_file() or name in files:
            raise ValueError('运行库文件异常')
        files[name] = hashlib.sha256(path.read_bytes()).hexdigest()
    if not {'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'} <= files.keys():
        raise ValueError('缺少受管理的运行库')
    path = payload.parent / f'owl-runtime-v{version}.json'
    path.write_text(json.dumps(dict(product='com.owl.desktop', version=version, files=files),
                               sort_keys=True), encoding='ascii')
    return path


def windows_setup(payload, output, version, smoke):
    """用 Inno Setup 6 打包，流水线在一次性 Windows 运行器验证安装及覆盖升级。"""
    compiler = shutil.which('ISCC.exe') or Path(os.environ['ProgramFiles(x86)']) / 'Inno Setup 6/ISCC.exe'
    if not Path(compiler).is_file():
        raise ValueError('需要 Inno Setup 6.3 或更高版本的 ISCC.exe')
    manifest = runtime_inventory(payload, version)
    subprocess.run([compiler, '/Qp', f'/DInventory={manifest}', f'/DOwlVersion={version}', f'/DPayload={payload}',
                    f'/DOutputFolder={output.parent}', Path(__file__).with_name('owl.iss')], check=True)
    if smoke:
        if os.environ.get('OWL_INSTALLER_RUNNER') != 'github-hosted':
            raise ValueError('安装验收只在 GitHub 临时运行器运行')
        dest = output.parent / 'Install Test'
        args = [output, '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/NOICONS', f'/DIR={dest}']
        for _ in range(2):
            subprocess.run(args, timeout=120, check=True)
            compare(payload, dest)
            if (dest / manifest.name).read_bytes() != manifest.read_bytes():
                raise ValueError('运行库清单安装失败')
            marker = subprocess.check_output([dest / 'Owl.exe', '--build-info'], text=True, timeout=30)
            if marker.strip() != f'owl-build/official/{version}/end':
                raise ValueError('安装后的程序身份错误')
        subprocess.run([dest / 'unins000.exe', '/VERYSILENT', '/NORESTART'], timeout=90, check=True)


def build(archive, platform, version, smoke=False):
    """原生工具仅在对应宿主运行，验证通过后才移动到成品目录。"""
    mac = platform == 'macos-arm64'
    if sys.platform != ('darwin' if mac else 'win32'):
        raise ValueError('请在目标系统上构建安装程序')
    name = archive.stem + ('.dmg' if mac else '-setup.exe')
    with tempfile.TemporaryDirectory(prefix='owl-setup-', dir=archive.parent) as tmp:
        root = Path(tmp).resolve()
        payload = root / archive.stem
        output = root / name
        if mac:
            subprocess.run(['ditto', '-x', '-k', archive, root], check=True)
            disk_image(payload, output)
        else:
            with zipfile.ZipFile(archive) as bundle:
                bundle.extractall(root)
            windows_setup(payload, output, version, smoke)
        return output.replace(archive.parent / name)
