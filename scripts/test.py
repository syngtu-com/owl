"""工作区测试覆盖业务功能和开发模拟，另行核对本机兼容补丁。

@author Andersen
"""
import sys

import sandbox_checks

from check import check
from frontend import build_frontend
from project import development_paths, host, options, run


def main():
    """快速模式跳过静态检查、视觉回归和脚本测试。"""
    args = options(__doc__, testing=True)
    build_frontend()
    if not args.rust_only:
        run('cargo', 'fmt', '--all', '--check')
        run('cargo', 'clippy', '--locked', '--workspace', '--all-targets', '--all-features',
            '--no-deps', '--', '-D', 'warnings')
    development_paths()
    run('cargo', 'test', '--locked', '--workspace', '--no-fail-fast')
    if host()[1] == 'macos-arm64':
        run('cargo', 'test', '--locked', '-p', 'core-text', 'font_traits_compatibility_tests')
        if not args.rust_only:
            run('cargo', 'test', '--locked', '-p', 'owl-ui', '--features', 'visual-tests', '--test', 'mail_visual')
    if not args.rust_only:
        sandbox_checks.checks(client=True)
        check()
        run(sys.executable, '-m', 'unittest', 'discover', '-s', 'scripts', '-p', 'test_*.py')


if __name__ == '__main__':
    main()
