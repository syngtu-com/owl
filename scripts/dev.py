"""在隔离的数据和凭据域中调试客户端。

@author Andersen
"""
import os
from pathlib import Path
import re
import subprocess
import sys

import package_macos
from frontend import build_frontend
from project import development_paths, metadata, options, run
from release import DEVELOPMENT, ROOT


def bundle(product, directory):
    """复用固定的开发应用。已有进程时保留原包和未保存草稿。"""
    output = directory
    if product == DEVELOPMENT and os.getenv('OWL_DEVELOPMENT_BUNDLE_DIR'):
        output = Path(os.environ['OWL_DEVELOPMENT_BUNDLE_DIR'])
        if not output.is_absolute():
            raise ValueError('开发版目录必须是绝对路径')
    path = output / (product.name + '.app')
    pattern = '^' + re.escape(str(path / 'Contents/MacOS' / product.binary)) + '( |$)'
    status = subprocess.run(['pgrep', '-f', pattern], stdout=subprocess.DEVNULL)
    if status.returncode != 1:
        raise RuntimeError(f'无法确认 {path.name} 已退出，请保存草稿并正常退出后再更新')
    return package_macos.assemble(product, directory, False, output)


def development_microsoft():
    """本机开发版按需读取仓库级公开应用编号。CI、独立源码和显式环境配置不受影响。"""
    key = 'OWL_MICROSOFT_CLIENT_ID'
    if key in os.environ or os.getenv('CI') or not (ROOT / '.git').exists():
        return
    result = subprocess.run(['git', 'config', '--local', '--get', 'owl.microsoftClientId'],
                            cwd=ROOT, capture_output=True, text=True)
    if result.returncode == 1:
        return
    result.check_returncode()
    os.environ[key] = result.stdout.strip()


def main():
    """默认在开发身份运行。仅编译模式不替换应用，也不打开任何邮箱。"""
    args = options(__doc__, development=True)
    metadata()
    development_paths()
    development_microsoft()
    build_frontend()
    directory = ROOT / 'target/debug'
    run('cargo', 'build', '--locked', '-p', DEVELOPMENT.binary)
    if args.build_only:
        return
    if sys.platform == 'darwin':
        run('open', bundle(DEVELOPMENT, directory))
    else:
        exe = directory / (DEVELOPMENT.binary + ('.exe' if os.name == 'nt' else ''))
        run(exe)


if __name__ == '__main__':
    raise SystemExit(main())
