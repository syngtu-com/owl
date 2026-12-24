"""所有身份共用业务测试，单独覆盖开发模拟和本机兼容补丁。

@author Andersen
"""
import sys

from check import check
from project import development_paths, host, options, run


def main():
    """快速模式跳过静态检查、视觉回归和脚本测试。"""
    args = options(__doc__, 'all', testing=True)
    if not args.rust_only:
        run('cargo', 'fmt', '--all', '--check')
        run('cargo', 'clippy', '--locked', '--workspace', '--all-targets', '--all-features',
            '--no-deps', '--', '-D', 'warnings')
    run('cargo', 'test', '--locked', '--workspace', '--no-fail-fast')
    development_paths()
    run('cargo', 'test', '--locked', '-p', 'owl', '--features', 'development')
    if host()[1] == 'macos-arm64':
        run('cargo', 'test', '--locked', '-p', 'core-text', 'font_traits_compatibility_tests')
        if not args.rust_only:
            run('cargo', 'test', '--locked', '-p', 'owl-ui', '--features', 'visual-tests', '--test', 'mail_visual')
    if not args.rust_only:
        check()
        run(sys.executable, '-m', 'unittest', 'discover', '-s', 'scripts', '-p', 'test_*.py')


if __name__ == '__main__':
    main()
