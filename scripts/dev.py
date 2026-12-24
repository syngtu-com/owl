"""在隔离的数据和凭据域中调试客户端。

@author Andersen
"""
import os
from pathlib import Path
import re
import subprocess
import sys

import package_macos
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


def main():
    """默认在开发身份运行。仅编译模式不替换应用，也不打开任何邮箱。"""
    args = options(__doc__, development=True)
    metadata()
    development_paths()
    apps = []
    directory = ROOT / 'target/debug'
    for _ in args.products:
        product = DEVELOPMENT
        run('cargo', 'build', '--locked', '-p', product.binary, *product.features)
        if args.build_only:
            continue
        if sys.platform == 'darwin':
            apps.append(bundle(product, directory))
        else:
            exe = directory / (product.binary + ('.exe' if os.name == 'nt' else ''))
            apps.append(subprocess.Popen([exe], cwd=ROOT))
    if sys.platform == 'darwin':
        for app in apps:
            run('open', app)
    else:
        return int(any([app.wait() for app in apps]))


if __name__ == '__main__':
    raise SystemExit(main())
