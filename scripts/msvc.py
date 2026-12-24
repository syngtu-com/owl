"""在 Windows CI 中固定 x64 MSVC 工具路径，避免误用 Git Bash 的 link.exe。

@author Andersen
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

# 指定 Cargo 的微软 x64 目标链接器。
LINKER = 'CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER'


def configure():
    """仅将已存在的微软 x64 链接器加入后续构建环境。"""
    tools = os.environ.get('VCToolsInstallDir')
    if not tools:
        raise ValueError('未初始化 Visual Studio 开发环境')
    linker = Path(tools) / 'bin/Hostx64/x64/link.exe'
    if not linker.is_file():
        raise FileNotFoundError(linker)
    for key, line in [('GITHUB_PATH', linker.parent), ('GITHUB_ENV', f'{LINKER}={linker}')]:
        with Path(os.environ[key]).open('a', encoding='utf-8') as output:
            print(line, file=output)


def verify():
    # 宿主构建脚本不一定使用 Cargo 目标配置，必须同时检查进程搜索顺序。
    """确认宿主和目标的链接器一致，并编译运行独立探针。"""
    resolved = shutil.which('link.exe')
    if not resolved or not Path(resolved).samefile(os.environ[LINKER]):
        raise ValueError(f'MSVC 链接器路径错误 {resolved}')
    with tempfile.TemporaryDirectory() as workspace:
        folder = Path(workspace)
        (folder / 'probe.rs').write_text('fn main() {}', encoding='utf-8')
        subprocess.run(['rustc', 'probe.rs', '-o', 'probe.exe'], cwd=folder, check=True)
        subprocess.run([str(folder / 'probe.exe')], cwd=folder, check=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['configure', 'verify'])
    args = parser.parse_args()
    if args.action == 'configure':
        configure()
    else:
        verify()
