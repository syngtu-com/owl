"""为本机和流水线统一发行编译参数，防止诊断位置暴露构建目录。

@author Andersen
"""
import argparse
import os
import subprocess

from release import PRODUCTS, ROOT, source_paths


def release_environment(env):
    """沿用调用方的 Rust 参数。按 Cargo 分隔符编码，保留路径内的空格。"""
    result = dict(env)
    encoded = result.get('CARGO_ENCODED_RUSTFLAGS')
    if encoded is None:
        flags = result.get('RUSTFLAGS', '').split()
    else:
        flags = encoded.split('\x1f') if encoded else []
    for path, label in source_paths(env):
        for directory in dict.fromkeys((path.absolute(), path.resolve())):
            if directory.parent != directory:
                flags.append(f'--remap-path-prefix={directory}={label}')
    result['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(flags)
    return result


def compile_release(product, target=None):
    """仅对发行构建替换源文件路径，保留开发版调试位置和原有应用身份。"""
    command = ['cargo', 'build', '--locked', '--release', '-p', product.binary, *product.features]
    if target:
        command.extend(['--target', target])
    print(*command, flush=True)
    subprocess.run(command, cwd=ROOT, check=True, env=release_environment(os.environ))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('identity', choices=PRODUCTS)
    parser.add_argument('--target')
    args = parser.parse_args()
    compile_release(PRODUCTS[args.identity], args.target)
