"""为本机和流水线统一发行编译参数，防止诊断位置暴露构建目录。

@author Andersen
"""
import argparse
import hashlib
import os
import subprocess

from release import OFFICIAL, ROOT, source_paths


# Owl 已验证域对应的公开应用编号摘要，轮换应用时须和正式构建变量一起更新。
MICROSOFT_ID_SHA256 = 'c8da1b1b73424f26bebc614ce93b9b07c5190cf82ca7cea8009a05f890d56dd3'


def check_microsoft_id(env):
    """仅限正式候选包。拒绝缺失或误填的应用编号，避免静默发布无法登录的版本。"""
    value = env.get('OWL_MICROSOFT_CLIENT_ID', '')
    if hashlib.sha256(value.encode('utf-8')).hexdigest() != MICROSOFT_ID_SHA256:
        raise ValueError('请核对正式构建变量 OWL_MICROSOFT_CLIENT_ID 与 Owl 应用注册')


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


def compile_release(target=None):
    """仅对发行构建替换源文件路径，保留开发版调试位置和原有应用身份。"""
    command = ['cargo', 'build', '--locked', '--release', '-p', OFFICIAL.binary]
    if target:
        command.extend(['--target', target])
    print(*command, flush=True)
    env = release_environment(os.environ)
    # 安装目录可能仅对用户可读。沙箱不能依赖旁载的 CRT，也不能为解码放宽目录权限。
    if target == 'x86_64-pc-windows-msvc' or (target is None and os.name == 'nt'):
        env['CARGO_ENCODED_RUSTFLAGS'] += '\x1f-Ctarget-feature=+crt-static'
    subprocess.run(command, cwd=ROOT, check=True, env=env)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target')
    parser.add_argument('--official', action='store_true')
    args = parser.parse_args()
    if args.official:
        check_microsoft_id(os.environ)
    compile_release(args.target)
