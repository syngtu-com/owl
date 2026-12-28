"""使用固定历史源码和合成记录检查从 v1.0.6 或 v2.0.0 升级、保存和再次启动。
@author Andersen
"""
import argparse
import os
import sqlite3
from contextlib import closing
from pathlib import Path
import shutil
import subprocess
import tempfile

from release import ROOT

# 固定基线对象，避免误用同名分支、移动的标签或工作区中的旧二进制。
BASELINES = {
    "1.0.6": "6de487e8f605946ffbc9b7ca471b4eaa3841e2ec",
    "2.0.0": "3ac8035ecf504cf911d0097b43a4f2709ed7c688",
}
DRIVER = Path("crates/owl-storage/examples/compatibility.rs")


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


def main():
    """旧版和新版分别编译同一驱动。每次运行创建独立库，离线执行。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--from-version", choices=BASELINES, default="1.0.6",
                        help="选择固定发布版本生成离线数据，默认保留 v1.0.6 升级验收")
    parser.add_argument("--desktop-fixture", action="store_true",
                        help="额外生成旧版原生窗口回归用合成库，输出到独立临时目录")
    parser.add_argument("--ci-target", choices=("aarch64-apple-darwin", "x86_64-pc-windows-msvc"),
                        help="候选构建按当前平台预取锁定的旧版依赖，测试阶段仍离线运行")
    args = parser.parse_args()
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target, prefix="owl-compat-") as tmp:
        work = Path(tmp)
        (work / "fixture").touch()
        archive = work / "old.tar"
        old = work / "baseline"
        old.mkdir()
        subprocess.run(["git", "archive", "--format=tar", "-o", archive, BASELINES[args.from_version]],
                       cwd=ROOT, check=True)
        subprocess.run(["tar", "-xf", archive, "-C", old], check=True)
        (old / DRIVER).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / DRIVER, old / DRIVER)
        # 候选作业已准备新版依赖。避免只在开发机缓存齐全时才能复现旧版。
        target_args = ["--target", args.ci_target] if args.ci_target else []
        if target_args:
            subprocess.run(["cargo", "fetch", "--locked", "--manifest-path",
                            old / "Cargo.toml", *target_args], cwd=ROOT, check=True)
        # 旧版写库，新版首次打开、回写草稿，再由新进程验证持久化结果。
        src = work / "database/mail.sqlite"
        for project, phase in ((old, "seed"), (ROOT, "upgrade"), (ROOT, "reopen")):
            subprocess.run(["cargo", "run", "--offline", "--locked", *target_args,
                            "--manifest-path", project / "Cargo.toml",
                            "-p", "owl-storage", "--example", "compatibility",
                            "--", work.name, phase, args.from_version], cwd=ROOT, check=True,
                           env={**os.environ, "CARGO_TARGET_DIR": str(target)})
            current = snapshot(src)
            if project == old:
                original = current
            elif current != original:
                changed = [table for table, rows in original.items() if current[table] != rows]
                raise RuntimeError(f"{phase} 发生身份或附件变动 {changed}")
            print(f"PASS {phase} SQLite integrity, identities and attachment bytes", flush=True)
            if project == old and args.desktop_fixture:
                # SQLite 备份包含 WAL 里已提交的记录，始终只读取本轮合成库。
                out = Path(tempfile.mkdtemp(prefix="legacy-ui-", dir=target))
                with closing(sqlite3.connect(src.as_uri() + "?mode=ro", uri=True)) as source:
                    with closing(sqlite3.connect(out / "legacy-106.sqlite")) as dest:
                        source.backup(dest)
                print(f"FIXTURE {out}", flush=True)


if __name__ == "__main__":
    main()
