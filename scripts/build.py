"""生成本机应用、发行压缩包及其 SHA-256 摘要。

@author Andersen
"""
from check import check
from compile_release import compile_release
import package_macos
from frontend import build_frontend
from project import host, options, read, run
from release import OFFICIAL, ROOT, native_package, package, project_version


def main():
    """由干净提交生成可追溯的正式包，本地试编译不写入提交号。"""
    options(__doc__)
    triple, platform = host()
    build_frontend()
    run('cargo', 'fetch', '--locked', '--target', triple)
    check()
    binary_dir = ROOT / 'target/release'
    revision = None
    if (ROOT / '.git').exists() and not read('git', 'status', '--porcelain'):
        revision = read('git', 'rev-parse', 'HEAD')
    compile_release()
    if platform == 'macos-arm64':
        package_macos.assemble(OFFICIAL, binary_dir, False)
    path = package(platform, project_version(), binary_dir, ROOT / 'target/dist', revision=revision)
    print(path, native_package(path, platform, project_version()), flush=True)


if __name__ == '__main__':
    main()
