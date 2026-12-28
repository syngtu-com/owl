"""在本机和 CI 对同批次的隔离样例与发行程序执行验收。@author Andersen"""
import argparse
import os
import subprocess
from pathlib import Path

from project import ROOT, run


def examples(target=None):
    """按本次构建的目标路径定位测试程序，禁止从 PATH 猜测可执行文件。"""
    base = Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'target'))
    return base / (target or '') / 'debug' / 'examples'


def verify(exe, *, target=None, env=None, release=False):
    """Windows 由外层监控启动并核对事件、窗口和退出状态，其他系统直接执行。"""
    exe = Path(exe).resolve(strict=True)
    args = [exe]
    if os.name == 'nt':
        args.insert(0, examples(target).resolve() / 'acceptance.exe')
    elif release:
        args.append('--check-isolation')
    elif exe.name == 'verify':
        args.append('--sandbox-only')
    subprocess.run(args, cwd=exe.parent, env=env, timeout=70, check=True)


def checks(target=None, *, client=False):
    """模拟握手失败并执行真实隔离测试，测试标记仅传入本轮宿主。"""
    flags = ['--target', target] if target else []
    run('cargo', 'build', '--locked', '-p', 'owl-sandbox', '--examples', *flags)
    tests = ['startup_failure', 'isolation']
    if client:
        run('cargo', 'build', '--locked', '-p', 'owl-tauri', '--example', 'verify', *flags)
        tests.append('verify')
    for name in tests:
        binary = name + ('.exe' if os.name == 'nt' else '')
        verify(examples(target) / binary, target=target, env={**os.environ, 'OWL_SANDBOX_SAMPLE': '1'})


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target', required=True)
    checks(parser.parse_args().target)
