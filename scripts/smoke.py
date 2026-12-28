"""从本地 Release 归档启动独立测试进程，检查包身份、签名、数据库及进程存活。

@author Andersen
"""
from contextlib import closing
import json
import os
import plistlib
import sqlite3
import subprocess
import tempfile
import time
import zipfile
from pathlib import Path

import sandbox_checks
from project import host, options, run
from release import OFFICIAL, DEVELOPMENT, ROOT, archive_hash, project_version, verify_archive, verify_identity


def unpack(product, root):
    """校验摘要、许可、应用身份及本机签名后才允许启动。"""
    platform = host()[1]
    path = ROOT / 'target/dist' / f'{product.slug}-v{project_version()}-{platform}.zip'
    digest = archive_hash(path)
    verify_archive(path, path.stem, platform, product)
    expected = path.with_suffix('.zip.sha256').read_text(encoding='ascii').split()
    if expected != [digest, path.name]:
        raise ValueError(f'归档摘要不匹配 {path}')
    name, binary = product.name, product.binary
    base = root / path.stem
    allowed = {'README.md', *product.sources()}
    with zipfile.ZipFile(path) as contents:
        for item in contents.namelist():
            relative = item.removeprefix(path.stem + '/').removeprefix(name + '.app/Contents/Resources/')
            if relative.lower().endswith('.md') and relative not in allowed:
                raise ValueError(f'未审核的归档文档 {item}')
            if '..' in Path(item).parts or Path(item).is_absolute() or '/private/' in item or item.endswith(('.sqlite', '.key', '.env')):
                raise ValueError(f'异常归档内容 {item}')
        if platform == 'windows-x64':
            contents.extractall(root)
            return base / (name + '.exe')
    run('ditto', '-x', '-k', path, root)
    app = base / (name + '.app')
    run('codesign', '--verify', '--deep', '--strict', app)
    info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
    bundle_id = product.identifier
    if (info['CFBundleName'], info['CFBundleIdentifier'], info['CFBundleExecutable'], info['CFBundleVersion']) != (
            name, bundle_id, binary, project_version()) or 'LSEnvironment' in info:
        raise ValueError(f'应用身份或版本不匹配 {app}')
    return app / 'Contents/MacOS' / binary


def check_distribution(exe, product):
    """拒绝身份不符的二进制和嵌入开发模拟数据的发行包。"""
    verify_identity(exe, product)
    if b'sample.example.invalid/owl.png' in exe.read_bytes():
        raise ValueError('发行程序包含开发邮箱素材')


def main():
    """验证正式版使用预期空目录，退出时仅终止本次创建的子进程。"""
    options(__doc__)
    product = OFFICIAL
    with tempfile.TemporaryDirectory(prefix='owl-validation-') as tmp:
        root = Path(tmp)
        env = os.environ.copy()
        # 启动维护任务只能接触本次验收创建的缓存，避免访问本机正式升级缓存。
        for key in ('TMPDIR', 'TEMP', 'TMP'):
            env[key] = str(root)
        for identity in (OFFICIAL, DEVELOPMENT):
            env[identity.data_env] = str(root / identity.identity)
        exe = unpack(product, root)
        check_distribution(exe, product)
        # 在发行包目录原位启动，覆盖受限进程加载本机运行库及管道权限。
        if os.name == 'nt':
            run('cargo', 'build', '--locked', '-p', 'owl-sandbox', '--example', 'acceptance')
        sandbox_checks.verify(exe, env=env, release=True)
        print('邮件与图片进程隔离自检通过', flush=True)
        child = subprocess.Popen([exe], cwd=exe.parent, env=env)
        try:
            time.sleep(5)
            path = Path(env[product.data_env]) / 'mail.sqlite'
            if child.poll() is not None or not path.is_file():
                raise RuntimeError(f'{product.name} 未能在独立目录启动')
            if (path.parent / 'credentials.sqlite').exists():
                raise ValueError('空账户启动不应初始化凭据库')
            with closing(sqlite3.connect(path.as_uri() + '?mode=ro', uri=True)) as db:
                if db.execute('PRAGMA quick_check').fetchone()[0] != 'ok':
                    raise ValueError('数据库校验失败')
                count = db.execute('SELECT COUNT(*) FROM messages').fetchone()[0]
                profiles = db.execute("SELECT value FROM preferences WHERE key='profiles'").fetchone()
                if count or not profiles or json.loads(profiles[0])['accounts']:
                    raise ValueError('全新安装不应预置邮箱或邮件')
                print(product.name, '启动成功，首次使用无预置邮箱或邮件')
        finally:
            if child.poll() is None:
                child.terminate()
            child.wait(timeout=12)


if __name__ == '__main__':
    main()
