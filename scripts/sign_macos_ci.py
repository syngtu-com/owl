"""在单次 macOS 候选打包期间使用独立钥匙串。禁止把签名材料传给打包子进程。

@author Andersen
"""
import base64
from contextlib import contextmanager
import os
from pathlib import Path
import re
import secrets
import shlex
import subprocess
import sys
import tempfile


def security(operation, *args):
    """仅报告失败的操作名，命令参数和工具输出可能包含敏感数据。"""
    result = subprocess.run(['/usr/bin/security', operation, *args], capture_output=True)
    if result.returncode:
        raise RuntimeError(f'临时签名钥匙串操作失败：{operation}')


@contextmanager
def temporary_identity(bundle, password, fingerprint):
    """向独立临时钥匙串导入一个加密的 P12，退出时只删除本次创建的钥匙串。"""
    if not bundle or not password or not re.fullmatch('[a-fA-F0-9]{40}', fingerprint):
        raise ValueError('缺少固定签名材料或证书指纹无效，禁止回退到临时签名')
    with tempfile.TemporaryDirectory(prefix='owl-ci-sign-') as tmp:
        keychain = str(Path(tmp) / 'signing.keychain-db')
        archive = Path(tmp) / 'identity.p12'
        archive.write_bytes(base64.b64decode(bundle, validate=True))
        passphrase = secrets.token_hex(32)
        original = shlex.split(subprocess.check_output(
            ['/usr/bin/security', 'list-keychains', '-d', 'user'], text=True))
        security('create-keychain', '-p', passphrase, keychain)
        try:
            security('unlock-keychain', '-p', passphrase, keychain)
            security('import', str(archive), '-k', keychain, '-P', password,
                     '-f', 'pkcs12', '-T', '/usr/bin/codesign')
            archive.unlink()
            security('set-key-partition-list', '-S', 'apple-tool:,apple:,codesign:',
                     '-s', '-k', passphrase, keychain)
            # codesign 查找签名链时也会用用户搜索列表。退出时恢复原有顺序。
            security('list-keychains', '-d', 'user', '-s', keychain, *original)
            yield keychain
        finally:
            try:
                security('list-keychains', '-d', 'user', '-s', *original)
            finally:
                security('delete-keychain', keychain)


def main():
    """仅接受官方主分支的托管 macOS 候选，使用固定的打包命令和当前提交。"""
    bundle = os.environ.pop('OWL_MACOS_P12', '')
    password = os.environ.pop('OWL_MACOS_P12_PASSWORD', '')
    fingerprint = os.environ.get('OWL_MACOS_SELF_SIGN_SHA1', '')
    if (sys.platform != 'darwin' or os.environ.get('GITHUB_REPOSITORY') != 'syngtu-com/owl'
            or os.environ.get('GITHUB_EVENT_NAME') != 'push'
            or os.environ.get('GITHUB_REF') != 'refs/heads/main'
            or os.environ.get('RUNNER_ENVIRONMENT') != 'github-hosted'
            or not os.environ.get('OWL_CANDIDATE_TAG')):
        raise RuntimeError('只允许官方主分支 macOS 候选包使用发行签名')
    with temporary_identity(bundle, password, fingerprint) as keychain:
        subprocess.run([sys.executable, 'scripts/release.py', 'package', '--smoke-installer',
                        '--revision', os.environ['GITHUB_SHA'], '--platform', 'macos-arm64',
                        '--binary-dir', 'target/aarch64-apple-darwin/release'],
                       env=dict(os.environ, OWL_MACOS_SIGN_KEYCHAIN=keychain), check=True)


if __name__ == '__main__':
    main()
