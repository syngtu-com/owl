"""在构建业务程序之前生成静态资源，安装阶段禁止依赖生命周期脚本。
@author Andersen
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parent.parent / 'frontend'


def build_frontend(ci=False):
    """按 npm 锁文件构建 Vue，不向子进程传递签名和客户端变量。"""
    npm = shutil.which('npm')
    if not npm:
        raise RuntimeError('编译桌面界面需要 Node.js 24 和 npm')
    env = {k: v for k, v in os.environ.items() if not k.startswith(('OWL_', 'APPLE_', 'GITHUB_', 'GH_'))}
    if ci or not (ROOT / 'node_modules/.bin').is_dir():
        subprocess.run([npm, 'ci', '--ignore-scripts', '--no-audit', '--no-fund'], cwd=ROOT, env=env, check=True)
    subprocess.run([npm, 'run', 'build'], cwd=ROOT, env=env, check=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--ci', action='store_true')
    build_frontend(parser.parse_args().ci)
