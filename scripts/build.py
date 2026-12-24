"""生成本机应用、发行压缩包及其 SHA-256 摘要。

@author Andersen
"""
from check import check
import package_macos
from project import host, options, read, run
from release import OFFICIAL, ROOT, archive_hash, package, project_version


def main():
    """按身份串行构建，归档完成后才能让下一次编译替换同名程序。"""
    products = options(__doc__).products
    triple, platform = host()
    run('cargo', 'fetch', '--locked', '--target', triple)
    check()
    binary_dir = ROOT / 'target/release'
    for product in products:
        revision = None
        if product == OFFICIAL and (ROOT / '.git').exists() and not read('git', 'status', '--porcelain'):
            revision = read('git', 'rev-parse', 'HEAD')
        run('cargo', 'build', '--locked', '--release', '-p', product.binary, *product.features)
        if platform == 'macos-arm64':
            package_macos.assemble(product, binary_dir, False)
        path = package(platform, project_version(product), binary_dir, ROOT / 'target/dist', product, revision)
        digest = archive_hash(path)
        path.with_suffix('.zip.sha256').write_text(f'{digest}  {path.name}\n', encoding='ascii')
        print(path, digest, flush=True)


if __name__ == '__main__':
    main()
