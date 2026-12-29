"""从同一平台已经验收的 ZIP 制作原生安装程序，不从本机其他目录采集文件。

@author Andersen
"""
from contextlib import contextmanager
from importlib.util import find_spec
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import stat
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


# Finder 内容区和图标中心均以点为单位，背景与图标共用坐标。
WINDOW = (620, 340)
ICON_Y = 150
POSITIONS = {'Owl.app': (150, ICON_Y), 'Applications': (WINDOW[0] - 150, ICON_Y)}
BACKGROUND = '.background/install.tiff'


@contextmanager
def mounted(image, *, writable=False):
    """用独立挂载点处理镜像，避免同名卷冲突。卸载失败时禁止递归删除挂载卷。"""
    mount = Path(tempfile.mkdtemp(prefix='owl-volume-')).resolve()
    try:
        subprocess.run(['hdiutil', 'attach', '-quiet', '-readwrite' if writable else '-readonly',
                        '-nobrowse', '-noautoopen', '-mountpoint', mount, image], check=True)
        try:
            yield mount
        finally:
            subprocess.run(['hdiutil', 'detach', '-quiet', mount], check=True)
    finally:
        if mount.is_dir() and not mount.is_mount():
            mount.rmdir()


def stage_disk_image(payload, stage):
    """仅移动本次解压出的签名应用，许可已在签名前放入应用资源目录。"""
    app = payload / 'Owl.app'
    if app.is_symlink() or not app.is_dir():
        raise ValueError('缺少独立的 Owl.app')
    revision = payload / 'source.rev'
    if revision.is_symlink():
        raise ValueError('源码版本文件不能是链接')
    stage.mkdir()
    app.rename(stage / app.name)
    (stage / 'Applications').symlink_to('/Applications', target_is_directory=True)
    if revision.is_file():
        shutil.copyfile(revision, stage / revision.name)


def finder_layout(volume):
    """在已挂载卷内建立背景引用，避免嵌入临时目录路径或依赖 Finder 自动化。"""
    from ds_store import DSStore
    from mac_alias import Alias

    alias = Alias.for_file(str(volume / BACKGROUND))
    alias.volume.posix_path = '/Volumes/Owl'
    with DSStore.open(str(volume / '.DS_Store'), 'w+') as store:
        store['.']['vSrn'] = ('long', 1)
        store['.']['icvl'] = ('type', b'icnv')
        store['.']['bwsp'] = dict(
            WindowBounds='{{160, 140}, {%d, %d}}' % WINDOW, ShowSidebar=False,
            ShowToolbar=False, ShowStatusBar=False, ShowPathbar=False, ShowTabView=False,
            ContainerShowSidebar=False, PreviewPaneVisibility=False, SidebarWidth=0,
        )
        store['.']['icvp'] = dict(
            viewOptionsVersion=1, arrangeBy='none', iconSize=124.0, textSize=14.0,
            gridOffsetX=0.0, gridOffsetY=0.0, gridSpacing=100.0, scrollPositionX=0.0,
            scrollPositionY=0.0, labelOnBottom=True, showIconPreview=True, showItemInfo=False,
            backgroundColorRed=1.0, backgroundColorGreen=1.0, backgroundColorBlue=1.0,
            backgroundType=2, backgroundImageAlias=alias.to_bytes(),
        )
        for name, point in POSITIONS.items():
            store[name]['Iloc'] = point


def verify_disk_image(stage, volume):
    """回挂成品后检查实际可见项、拖放目标、背景引用、图标坐标和应用内容。"""
    from ds_store import DSStore
    from mac_alias import Alias

    visible = {p.name for p in volume.iterdir() if not p.name.startswith('.')
               and not p.lstat().st_flags & stat.UF_HIDDEN}
    link = volume / 'Applications'
    if visible != set(POSITIONS) or not link.is_symlink() or os.readlink(link) != '/Applications':
        raise ValueError('DMG 可见项目或应用程序快捷方式异常')
    compare(stage, volume)
    with DSStore.open(str(volume / '.DS_Store'), 'r') as store:
        view = store['.']['icvp']
        alias = Alias.from_bytes(view['backgroundImageAlias'])
        if (store['.']['icvl'] != (b'type', b'icnv') or view['backgroundType'] != 2
                or alias.target.posix_path != '/' + BACKGROUND
                or alias.target.cnid != (volume / BACKGROUND).stat().st_ino
                or any(store[name]['Iloc'] != point for name, point in POSITIONS.items())):
            raise ValueError('DMG 背景或图标位置异常')
    subprocess.run(['codesign', '--verify', '--deep', '--strict', volume / 'Owl.app'], check=True)


def disk_image(payload, output):
    """先在可写镜像布置窗口，再转换成只读压缩镜像。所有工作均在打包临时目录完成。"""
    if not find_spec('ds_store') or not find_spec('mac_alias'):
        raise RuntimeError('请先按 docs/distribution.md 安装 scripts/requirements-dmg.txt 中的镜像布局工具')
    stage = output.parent / 'volume'
    stage_disk_image(payload, stage)
    background = stage / BACKGROUND
    background.parent.mkdir()
    subprocess.run(['xcrun', 'swift', Path(__file__).with_name('dmg_background.swift'),
                    *map(str, WINDOW), str(ICON_Y), background], check=True)
    draft = output.parent / 'writable.dmg'
    subprocess.run(['hdiutil', 'create', '-quiet', '-volname', 'Owl', '-format', 'UDRW',
                    '-fs', 'HFS+', '-srcfolder', stage, draft], check=True)
    with mounted(draft, writable=True) as volume:
        if (stage / 'source.rev').is_file():
            os.chflags(volume / 'source.rev', stat.UF_HIDDEN)
        finder_layout(volume)
    subprocess.run(['hdiutil', 'convert', '-quiet', draft, '-format', 'UDZO', '-o', output], check=True)
    with mounted(output) as volume:
        verify_disk_image(stage, volume)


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


def check_windows_registration(dest, installed):
    """只读当前用户卸载项和开始菜单快捷方式，拒绝接管既有安装。"""
    script = r"""
$ErrorActionPreference = 'Stop'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\com.owl.desktop_is1'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Owl.lnk'
if (Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'Programs\Owl\Owl.exe')) {
    throw 'Unexpected default installation'
}
if ($env:OWL_TEST_PHASE -eq 'clean') {
    if ((Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath $link)) {
        throw 'Existing Owl registration or shortcut'
    }
} else {
    $dest = $env:OWL_TEST_INSTALL_DIR
    $entry = Get-ItemProperty -LiteralPath $key
    if ($entry.'Inno Setup: App Path' -ne $dest -or !(Test-Path -LiteralPath $link)) {
        throw 'Invalid installation path or missing shortcut'
    }
    $info = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    if ($info.TargetPath -ne (Join-Path $dest 'Owl.exe')) { throw 'Incorrect shortcut target' }
    if ($info.WorkingDirectory -ne $dest) { throw 'Incorrect shortcut working directory' }
    if ($info.Arguments) { throw 'Unexpected shortcut arguments' }
}
"""
    subprocess.run(['powershell.exe', '-NoProfile', '-NonInteractive', '-Command', script],
                   env={**os.environ, 'OWL_TEST_INSTALL_DIR': str(dest),
                        'OWL_TEST_PHASE': 'installed' if installed else 'clean'},
                   timeout=30, check=True)


def check_windows_install(payload, setup, manifest, version, *, real_binary):
    """在一次性运行器内安装到非默认目录，再不传 /DIR 覆盖，最后卸载并检查用户文件。"""
    if os.name != 'nt' or os.environ.get('OWL_INSTALLER_RUNNER') != 'github-hosted':
        raise ValueError('安装验收只在 GitHub 临时 Windows 运行器运行')
    # Windows 运行器的 TEMP 可能使用 8.3 短名。WScript.Shell 只展开目标路径，
    # 不展开工作目录。安装前统一为真实长路径，仍逐项严格核对注册项和快捷方式。
    dest = setup.parent.resolve(strict=True) / 'Install Test'
    if dest.exists() or dest.is_symlink():
        raise ValueError('安装验收目录已存在')
    check_windows_registration(dest, False)
    args = [setup, '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART']
    personal = {dest / 'personal.sqlite': b'local index', dest / 'notes' / 'draft.eml': b'local draft'}
    for first in (True, False):
        # 首装和覆盖分别走两套安装语言，静默流程不启动客户端。
        language = '/LANG:zh' if first else '/LANG:en'
        subprocess.run([*args, language] + ([f'/DIR={dest}'] if first else []), timeout=120, check=True)
        check_windows_registration(dest, True)
        compare(payload, dest)
        if (dest / manifest.name).read_bytes() != manifest.read_bytes():
            raise ValueError('运行库清单安装失败')
        if real_binary:
            marker = subprocess.check_output([dest / 'Owl.exe', '--build-info'], text=True, timeout=30)
            if marker.strip() != f'owl-build/official/{version}/end':
                raise ValueError('安装后的程序身份错误')
        if first:
            # 仅替换本次安装产生的模拟清单，以区分真正的同版修复和无操作返回。
            (dest / manifest.name).write_bytes(b'needs repair')
            for path, expected in personal.items():
                path.parent.mkdir(exist_ok=True)
                with path.open('xb') as f:
                    f.write(expected)
        elif any(path.read_bytes() != data for path, data in personal.items()):
            raise ValueError('覆盖安装改变了自建文件')
    subprocess.run([dest / 'unins000.exe', '/VERYSILENT', '/NORESTART'], timeout=90, check=True)
    check_windows_registration(dest, False)
    if (dest / 'Owl.exe').exists() or any(path.read_bytes() != data for path, data in personal.items()):
        raise ValueError('卸载后仍残留主程序或自建文件发生变化')


def windows_setup(payload, output, version, smoke):
    """用 Inno Setup 6 打包，流水线在一次性 Windows 运行器验证安装及覆盖升级。"""
    compiler = shutil.which('ISCC.exe') or Path(os.environ['ProgramFiles(x86)']) / 'Inno Setup 6/ISCC.exe'
    if not Path(compiler).is_file():
        raise ValueError('需要 Inno Setup 6.3 或更高版本的 ISCC.exe')
    manifest = runtime_inventory(payload, version)
    subprocess.run([compiler, '/Qp', f'/DInventory={manifest}', f'/DOwlVersion={version}', f'/DPayload={payload}',
                    f'/DOutputFolder={output.parent}', Path(__file__).with_name('owl.iss')], check=True)
    if smoke:
        check_windows_install(payload, output, manifest, version, real_binary=True)
    return manifest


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
