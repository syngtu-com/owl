"""对比用户指定的本机构建。每轮使用新的空目录，仅记录本次启动的子进程。

@author Andersen
"""
import argparse
import ctypes
import json
import os
from pathlib import Path
import re
import sqlite3
from statistics import median
import struct
import subprocess
import sys
import tempfile
import time


# 性能回归复用客户端提供的增量迁移，避免依赖外部测试工程。
CORE = Path(__file__).resolve().parents[1]


class Sampler:
    """Darwin proc_taskinfo 的 CPU 时间单位为 mach ticks，RSS 为字节。"""
    def __init__(self):
        """绑定系统进程采样接口并计算时钟刻度到毫秒的换算系数。"""
        # 只采样本脚本启动的进程，避免读取其他实例。
        self.proc = ctypes.CDLL('/usr/lib/libproc.dylib', use_errno=True).proc_pidinfo
        self.proc.argtypes = (ctypes.c_int, ctypes.c_int, ctypes.c_uint64, ctypes.c_void_p, ctypes.c_int)
        base = (ctypes.c_uint32 * 2)()
        if ctypes.CDLL(None).mach_timebase_info(ctypes.byref(base)) != 0 or not base[1]:
            raise RuntimeError('无法读取 mach 时钟频率')
        # 每个机器时钟刻度对应的毫秒数。
        self.ms = base[0] / base[1] / 1e6

    def sample(self, pid):
        """获取指定进程的常驻内存兆字节数和累计 CPU 毫秒数。"""
        buf = ctypes.create_string_buffer(96)
        if self.proc(pid, 4, 0, buf, len(buf)) != len(buf):  # PROC_PIDTASKINFO
            raise OSError(ctypes.get_errno(), '无法读取进程指标')
        _, rss, user, system = struct.unpack_from('=4Q', buf)
        return rss / 1e6, (user + system) * self.ms


def wait_started(child, root, start):
    # 主窗口 open_window 成功后写入 APP-001，不等同于完成首次 GPU 绘制。
    """等待当前临时库出现窗口打开记录，超时或进程退出时失败。"""
    path = root / 'runtime.sqlite'
    db = None
    try:
        while time.perf_counter() - start < 12:
            if child.poll() is not None:
                raise RuntimeError('程序在主窗口打开前退出')
            if path.exists():
                try:
                    if db is None:
                        db = sqlite3.connect(path.as_uri() + '?mode=ro', uri=True, timeout=0)
                    if db.execute("SELECT 1 FROM events WHERE code='APP-001' LIMIT 1").fetchone():
                        return (time.perf_counter() - start) * 1000
                except sqlite3.OperationalError:
                    pass  # 等待首次建表和事务提交
            time.sleep(.003)
        raise TimeoutError('未收到启动成功事件')
    finally:
        if db:
            db.close()


def seed(folder, count):
    """定量生成本机测试收件箱。仅处理刚创建的独立临时目录，不接入真实账号或凭据。"""
    path = folder / 'mail.sqlite'
    path.touch(mode=0o600, exist_ok=False)
    accounts = [dict(email=f'box{i}@example.invalid', imap='imap.example.invalid',
                     smtp='smtp.example.invalid') for i in range(2)]
    db = sqlite3.connect(path)
    try:
        for sql in sorted((CORE / 'migrations').glob('[0-9][0-9][0-9].sql')):
            db.executescript(sql.read_text(encoding='utf-8'))
        with db:
            profiles = json.dumps(dict(accounts=accounts, active=0, unified=True))
            db.execute("INSERT OR REPLACE INTO preferences VALUES ('profiles', ?)", (profiles,))
            for i in range(count):
                target = accounts[i % 2]
                key = target['email'] + '|' + target['imap']
                mail = dict(id=f'bench-{i}', folder='Inbox', previous=None, name='测试',
                            to=target['email'], cc='', subject=f'性能测试 {i}', body='Owl 本地邮件。' * 64,
                            time=1700000000 + i, unread=False, starred=i % 9 == 0, files=[],
                            message_id=f'{i}@example.invalid', reply_to='', in_reply_to='')
                mail['from'] = 'sender@example.invalid'
                db.execute('INSERT INTO messages VALUES(?,?,?)',
                           (key, mail['id'], json.dumps(mail, ensure_ascii=False)))
    finally:
        db.close()


def check_profile(exe):
    """仅采样已知数据目录可由临时环境变量隔离的程序，拒绝未识别的历史构建。"""
    if not re.search(rb'owl-build/(?:official|development)/[0-9]+\.[0-9]+\.[0-9]+(?:-[a-zA-Z0-9.-]+)?/end',
                     exe.read_bytes()):
        raise ValueError('无法确认待测程序的数据目录，已取消启动')


def run(exe, sampler, idle, messages):
    """在独立目录测量单次启动和空闲占用，仅清理本次启动的进程。"""
    with tempfile.TemporaryDirectory(prefix='owl-perf-') as folder:
        data = Path(folder).resolve()
        if messages:
            seed(data, messages)
        env = dict(os.environ, OWL_DATA_DIR=str(data), OWL_DEVELOPMENT_DATA_DIR=str(data))
        start = time.perf_counter()
        child = subprocess.Popen([exe], env=env, cwd=exe.parent, stdout=subprocess.DEVNULL)
        try:
            ready = wait_started(child, data, start)
            if ready >= 2000:
                raise TimeoutError('启动超出 2 秒采样窗口')
            time.sleep(max(0, start + 2 - time.perf_counter()))
            rss, cpu = sampler.sample(child.pid)
            begin = time.perf_counter()
            samples = [rss]
            while time.perf_counter() - begin < idle:
                time.sleep(.1)
                current, end_cpu = sampler.sample(child.pid)
                samples.append(current)
            elapsed = time.perf_counter() - begin
            if child.poll() is not None:
                raise RuntimeError('采样期间程序意外退出')
            return dict(start_ms=ready, startup_cpu_ms=cpu, rss_mb=median(samples),
                        idle_cpu_pct=(end_cpu - cpu) / (elapsed * 10))
        finally:
            if child.poll() is None:
                child.terminate()
            child.wait(timeout=10)


def main():
    """对指定程序执行多轮临时目录采样并汇总中位数。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binaries', nargs='+', type=Path, help='本机可信的 Owl 可执行文件')
    parser.add_argument('--messages', type=int, default=0, help='两个临时邮箱合计的合成邮件数，默认空库')
    parser.add_argument('--rounds', type=int, default=5)
    parser.add_argument('--idle', type=float, default=4)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if not 0 <= args.messages <= 100000:
        parser.error('合成邮件数应在 0 至 100000 之间')
    if sys.platform != 'darwin' or args.rounds < 1 or not 1 <= args.idle <= 120:
        parser.error('仅支持 macOS，至少一轮，空闲采样 1 至 120 秒')
    if args.output.exists():
        parser.error('输出文件已存在，请指定新文件')
    paths = [p.resolve(strict=True) for p in args.binaries]
    if len(set(paths)) != len(paths):
        parser.error('不能重复指定同一个程序')
    for path in paths:
        check_profile(path)
    sampler = Sampler()
    rows = [[] for _ in paths]
    for i in range(args.rounds + 1):
        order = list(range(len(paths)))
        if i % 2:
            order.reverse()
        for j in order:
            result = run(paths[j], sampler, args.idle, args.messages)
            print('warmup' if not i else i, j, result, flush=True)
            if i:
                rows[j].append(result)
    report = dict(messages=args.messages, rounds=args.rounds, idle_seconds=args.idle, results=[])
    for path, items in zip(paths, rows):
        summary = {key: round(median(item[key] for item in items), 4) for key in items[0]}
        report['results'].append(dict(binary=str(path), median=summary, samples=items))
        print(path, summary)
    with args.output.open('x', encoding='utf-8') as output:
        output.write(json.dumps(report, indent=2) + '\n')


if __name__ == '__main__':
    main()
