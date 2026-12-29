"""复用固定历史源码生成的合成库，逐一验证升级、保存和再次启动。
@author Andersen
"""
import argparse
import hashlib
import json
import os
import re
import sqlite3
from contextlib import closing
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from release import ROOT

# 固定基线对象，避免误用同名分支、移动的标签或工作区中的旧二进制。
BASELINES = {
    "1.0.6": "6de487e8f605946ffbc9b7ca471b4eaa3841e2ec",
    "2.0.0": "3ac8035ecf504cf911d0097b43a4f2709ed7c688",
    "2.0.4": "1fdfae10ef5215f187730b97aa848d6d824611d1",
}
# 仅缓存两个独立的模拟数据库。运行日志有 30 天保留期，提前更新样本。
DATABASES = ("mail.sqlite", "runtime.sqlite")
# 样本生成源码独立于新版验收代码，修改验收断言无需重建缓存。
DRIVER = ROOT / "crates/owl-storage/examples/compatibility"
# 14 天内可直接复用。CI 的轮换周期不超过日志保留期。
LIFETIME = 14 * 86400
# 本地缓存和当次工作流的传递目录分离，禁止从中加载可执行文件。
CACHE = ROOT / "target/upgrade-cache"
# 平台只从该目录取本轮产物，禁止将缓存目录混入安装包。
INPUTS = ROOT / "target/upgrade-inputs"


def report(message):
    """输出不含本地路径和凭据的分版本验收摘要。"""
    print(message, flush=True)
    if os.environ.get('GITHUB_STEP_SUMMARY'):
        with Path(os.environ['GITHUB_STEP_SUMMARY']).open('a', encoding='utf-8') as out:
            print('- ' + message, file=out)


def snapshot(path):
    """对本轮合成库做只读完整性检查，比较原信、草稿、附件和会话等记录的稳定身份。"""
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
        if db.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
            raise RuntimeError("跨版本数据库完整性检查失败")
        if db.execute("PRAGMA foreign_key_check").fetchone():
            raise RuntimeError("检测到无效关联")
        tables = {
            "messages": "account, id",
            "files": "id, content",
            "stationery": "id, owner, name",
            "ai_chats": "id",
            "ai_turns": "chat, position",
            "ai_results": "account, id",
            "todos": "id",
            "mail_analysis": "account, mail_id",
        }
        return {table: sorted(db.execute(f"SELECT {cols} FROM {table}"))
                for table, cols in tables.items()}


def fingerprint():
    """用种子源码及格式号隔离不兼容的样本集。"""
    digest = hashlib.sha256(b'owl-fixture-1')
    for name in ('seed.rs', 'shared.rs'):
        digest.update((DRIVER / name).read_bytes().replace(b'\r\n', b'\n'))
    return digest.hexdigest()


def validate(bases):
    """只接受稳定版本与不可移动的提交号，禁止将路径或标签直接交给 git。"""
    if not isinstance(bases, dict) or not bases:
        raise ValueError('缺少升级验收基线')
    for version, pin in bases.items():
        if (not isinstance(version, str) or not isinstance(pin, str)
                or not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+', version)
                or not re.fullmatch('[a-f0-9]{40}', pin) or BASELINES.get(version, pin) != pin):
            raise ValueError('升级验收基线或固定提交无效')
    if len(set(bases.values())) != len(bases):
        raise ValueError('不同版本指向同一提交')
    return bases


def digest(path):
    """仅处理受限大小的普通文件，不跟随缓存中的链接。"""
    if path.is_symlink() or not path.is_file() or not 0 < path.stat().st_size <= 16 * 1024 * 1024:
        raise ValueError('样本文件类型或大小无效')
    return hashlib.sha256(path.read_bytes()).hexdigest()


def verify(folder, version, pin):
    """校验来源、时效及两份库的摘要，返回绑定本轮产物的清单摘要。"""
    if folder.is_symlink() or {p.name for p in folder.iterdir()} != {*DATABASES, 'manifest.json'}:
        raise ValueError('样本目录内容异常')
    meta = folder / 'manifest.json'
    checksum = digest(meta)
    record = json.loads(meta.read_text(encoding='utf-8'))
    if (not isinstance(record, dict) or record.get('version') != version or record.get('pin') != pin
            or record.get('driver') != fingerprint() or not isinstance(record.get('created'), int)
            or not -300 <= time.time() - record['created'] < LIFETIME
            or record.get('files') != {name: digest(folder / name) for name in DATABASES}):
        raise ValueError('样本来源、有效期或摘要异常')
    return checksum


def build(project, example, triple=None, online=False):
    """只构建存储示例。CI 冷启动按需获取锁定依赖，不预取整个桌面工作区。"""
    target = ROOT / 'target'
    command = ['cargo', 'build', '--locked', '--manifest-path', project / 'Cargo.toml',
               '-p', 'owl-storage', '--example', example]
    if not online:
        command.append('--offline')
    if triple:
        command.extend(['--target', triple])
    subprocess.run(command, cwd=ROOT, check=True, env={**os.environ, 'CARGO_TARGET_DIR': str(target)})
    suffix = '.exe' if os.name == 'nt' else ''
    return target / (triple or '') / 'debug/examples' / (example + suffix)


def generate(out, version, pin, online):
    """固定历史提交只写一次空库。SQLite 备份合并 WAL，禁止复制配置与凭据。"""
    with tempfile.TemporaryDirectory(dir=ROOT / 'target', prefix='owl-compat-') as tmp:
        work = Path(tmp)
        (work / 'fixture').touch()
        archive = work / 'old.tar'
        old = work / 'baseline'
        old.mkdir()
        subprocess.run(['git', 'archive', '--format=tar', '-o', archive, pin], cwd=ROOT, check=True)
        subprocess.run(['tar', '-xf', archive, '-C', old], check=True)
        example = old / 'crates/owl-storage/examples/historical_seed'
        example.mkdir(parents=True)
        shutil.copyfile(DRIVER / 'seed.rs', example / 'main.rs')
        shutil.copyfile(DRIVER / 'shared.rs', example / 'shared.rs')
        exe = build(old, 'historical_seed', online=online)
        subprocess.run([exe, work.name, 'seed', version], cwd=ROOT, check=True)
        for name in DATABASES:
            source = work / 'database' / name
            with closing(sqlite3.connect(source.as_uri() + '?mode=ro', uri=True)) as db:
                with closing(sqlite3.connect(work / name)) as dest:
                    db.backup(dest)
                with closing(sqlite3.connect(work / name)) as dest:
                    if dest.execute('PRAGMA journal_mode=DELETE').fetchone() != ('delete',):
                        raise ValueError('合成库未完成 WAL 合并')
                    if dest.execute('PRAGMA integrity_check').fetchall() != [('ok',)]:
                        raise ValueError('合成库完整性检查失败')
            # 部分系统 SQLite 会留下共享内存文件。只复制完成检查点的主文件。
            shutil.copyfile(work / name, out / name)
        snapshot(out / 'mail.sqlite')
        meta = dict(version=version, pin=pin, driver=fingerprint(), created=int(time.time()),
                    files={name: digest(out / name) for name in DATABASES})
        (out / 'manifest.json').write_text(json.dumps(meta, sort_keys=True), encoding='utf-8')


def prepare(bases, cache, online=False, refresh=False):
    """逐个校验缓存，只有缺失、过期或损坏的版本需要重新生成。"""
    validate(bases)
    if cache.is_symlink():
        raise ValueError('禁止使用链接缓存目录')
    cache.mkdir(parents=True, exist_ok=True)
    install = online and os.environ.get('RUNNER_OS') == 'Linux'
    for version, pin in bases.items():
        folder = cache / pin
        if not refresh:
            try:
                verify(folder, version, pin)
                report(f'复用样本 v{version} · {pin}')
                continue
            except (ValueError, OSError):
                pass
        if install:
            subprocess.run(['rustup', 'toolchain', 'install', os.environ['RUSTUP_TOOLCHAIN'],
                            '--profile', 'minimal'], check=True)
            install = False
        report(f'生成样本 v{version} · {pin}')
        with tempfile.TemporaryDirectory(dir=cache) as tmp:
            fresh = Path(tmp) / 'new'
            fresh.mkdir()
            generate(fresh, version, pin, online)
            verify(fresh, version, pin)
            if folder.exists() or folder.is_symlink():
                folder.rename(Path(tmp) / 'stale')
            fresh.rename(folder)


def bundle_digest(bases, root):
    """校验选定样本，平台作业必须与生成作业的清单摘要完全相同。"""
    records = {pin: verify(root / pin, version, pin) for version, pin in validate(bases).items()}
    return hashlib.sha256(json.dumps(records, sort_keys=True).encode()).hexdigest()


def exercise(bases, root, triple=None, desktop=False, online=False):
    """当前驱动只编译一次。每个基线用独立副本，升级与重开分别启动新进程。"""
    validate(bases)
    exe = build(ROOT, 'compatibility', triple, online)
    for version, pin in bases.items():
        with tempfile.TemporaryDirectory(dir=ROOT / 'target', prefix='owl-compat-') as tmp:
            work = Path(tmp)
            (work / 'fixture').touch()
            home = work / 'database'
            shutil.copytree(root / pin, home, symlinks=True)
            verify(home, version, pin)
            db = home / 'mail.sqlite'
            original = snapshot(db)
            if desktop:
                out = Path(tempfile.mkdtemp(prefix='legacy-ui-', dir=ROOT / 'target'))
                shutil.copyfile(db, out / 'legacy-106.sqlite')
                print(f'FIXTURE {out}', flush=True)
            for phase in ('upgrade', 'reopen'):
                subprocess.run([exe, work.name, phase, version], cwd=ROOT, check=True)
                current = snapshot(db)
                changed = [table for table in original if current[table] != original[table]]
                if changed:
                    raise RuntimeError(f'{phase} 发生身份或附件变动 {changed}')
                report(f'v{version} · {phase} 通过 · 数据库完整性、记录关联与附件字节一致')


def main():
    """本地默认离线验证，CI 单独准备样本和验证，不从流转产物运行代码。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--from-version', choices=BASELINES, default='1.0.6')
    parser.add_argument('--all', action='store_true', help='离线验证全部固定历史基线')
    parser.add_argument('--refresh', action='store_true', help='忽略本地样本缓存')
    parser.add_argument('--desktop-fixture', action='store_true', help='导出旧版模拟库供原生回归使用')
    parser.add_argument('--ci-target', choices=('aarch64-apple-darwin', 'x86_64-pc-windows-msvc'))
    parser.add_argument('--stage', choices=('prepare', 'verify'))
    args = parser.parse_args()
    if args.stage:
        bases = validate(json.loads(os.environ['OWL_BASELINES']))
        if args.stage == 'prepare':
            prepare(bases, CACHE, online=True)
            INPUTS.mkdir(parents=True)
            for pin in bases.values():
                shutil.copytree(CACHE / pin, INPUTS / pin, symlinks=True)
            with Path(os.environ['GITHUB_OUTPUT']).open('a', encoding='utf-8') as out:
                print('digest=' + bundle_digest(bases, INPUTS), file=out)
        else:
            if bundle_digest(bases, INPUTS) != os.environ['OWL_FIXTURE_DIGEST']:
                raise ValueError('跨平台样本清单摘要不一致')
            exercise(bases, INPUTS, args.ci_target, online=True)
    else:
        bases = BASELINES if args.all else {args.from_version: BASELINES[args.from_version]}
        prepare(bases, CACHE, online=bool(args.ci_target), refresh=args.refresh)
        exercise(bases, CACHE, args.ci_target, args.desktop_fixture, online=bool(args.ci_target))


if __name__ == '__main__':
    main()
