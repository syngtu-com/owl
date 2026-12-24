"""构建目标与本机进程约定。

@author Andersen
"""
import argparse
import json
import os
from pathlib import Path
import subprocess

from release import OFFICIAL, PRODUCTS, ROOT
from licenses import TARGETS


def options(description, default='official', testing=False, development=False):
    """沿用工作区命令名称。发行产物只使用正式身份。"""
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument('identity', nargs='?', choices=[*PRODUCTS, 'all'], default=default)
    if testing:
        parser.add_argument('--rust-only', action='store_true')
    if development:
        parser.add_argument('--build-only', action='store_true')
    args = parser.parse_args()
    args.products = [OFFICIAL] if args.identity == 'all' else [PRODUCTS[args.identity]]
    return args


def run(*command):
    """固定在源码根目录运行，首个失败的子命令即中止流程。"""
    print(*command, flush=True)
    subprocess.run(command, cwd=ROOT, check=True)


def read(*command):
    """读取构建工具的 UTF-8 输出，去除命令附加的末尾换行。"""
    return subprocess.check_output(command, cwd=ROOT, encoding='utf-8').rstrip()


def host():
    """以 Rust 工具链宿主确定包格式，禁止误用其他平台的产物。"""
    triple = next(s.split()[1] for s in read('rustc', '-vV').splitlines() if s.startswith('host:'))
    for name, target in TARGETS.items():
        if triple == target:
            return triple, {'macOS': 'macos-arm64', 'Windows': 'windows-x64'}[name]
    raise ValueError(f'尚无 {triple} 的本机发行包')


def metadata():
    """只读取锁定的工作区成员，并拒绝从自定义目录取旧二进制。"""
    info = json.loads(read('cargo', 'metadata', '--locked', '--no-deps', '--format-version', '1'))
    if os.getenv('CARGO_BUILD_TARGET') or Path(info['target_directory']).resolve() != (ROOT / 'target').resolve():
        raise ValueError('请使用本机默认目标及项目 target 目录')
    return info


def development_paths():
    """优先使用显式开发目录，本机配置缺失时退回独立构建。流水线不读取个人配置。"""
    if os.environ.get('CI') or not (ROOT / '.git').exists():
        return
    for key, variable in [('developmentBundleDir', 'OWL_DEVELOPMENT_BUNDLE_DIR'),
                          ('developmentSamples', 'OWL_DEVELOPMENT_SAMPLES')]:
        if variable in os.environ:
            continue
        result = subprocess.run(['git', 'config', '--local', '--get', 'owl.' + key],
                                cwd=ROOT, capture_output=True, text=True)
        if result.returncode == 1:
            continue
        result.check_returncode()
        path = Path(result.stdout.rstrip('\n'))
        if path.is_absolute() and path.is_dir():
            os.environ[variable] = str(path)
