"""按已公开的上一稳定版和完整 Git 差异决定升级验收范围。

@author Andersen
"""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time

import compatibility
import publish
from release import ROOT

# 只放行可确定不涉及持久化的路径。新增目录、脚本及原生桥接默认完整验收。
LIGHT_PREFIXES = ('docs/', 'locales/', 'frontend/tests/', 'frontend/gallery/',
                  'frontend/src/shared/i18n/', 'crates/owl-render/', 'assets/providers/')
# 正常发版随版本号更新的元数据，实际依赖变化另行比较。
METADATA = {'scripts/publish.py', 'third-party/manifest.json', 'README.md'}


def previous(api, tag):
    """只认公开稳定发行，用仓库完整标签对象固定源码。重跑候选时跳过该版本本身。"""
    page = 1
    choices = []
    while True:
        rows = api('GET', f'/releases?per_page=100&page={page}')
        for row in rows:
            name = row['tag_name']
            if (not row['draft'] and not row['prerelease'] and row['published_at'] and name != tag
                    and re.fullmatch(r'v[0-9]+\.[0-9]+\.[0-9]+', name)):
                choices.append((row['published_at'], name))
        if len(rows) < 100:
            break
        page += 1
    if not choices:
        raise ValueError('无法定位已公开的上一稳定版，停止验收')
    name = max(choices)[1]
    ref = api('GET', '/git/ref/tags/' + name)
    if not ref or ref['ref'] != 'refs/tags/' + name or ref['object']['type'] != 'commit':
        raise ValueError('稳定版缺少对应的轻量标签')
    pin = ref['object']['sha']
    compatibility.validate({name[1:]: pin})
    return name[1:], pin


def light(path):
    """前端布局、文案、渲染与测试可走近期版本。配置、存储与未知路径从严。"""
    return (path in METADATA or path.startswith(LIGHT_PREFIXES)
            or (path.startswith(('frontend/src/features/', 'frontend/src/layouts/',
                                 'frontend/src/shared/ui/')) and path.endswith(('.vue', '.css'))))


def historical_reason(start, end, root=ROOT):
    """比较两个完整快照，跨目录移动按删除和新增处理。仅忽略工作区自身版本替换。"""
    def git(*args):
        """仅访问本地对象，不依赖工作树、最后一次提交或 API 返回的文件列表。"""
        return subprocess.check_output(['git', *args], cwd=root)

    try:
        git('merge-base', '--is-ancestor', start, end)
        raw = git('diff', '--name-only', '--no-renames', '--no-ext-diff', '-z', start, end, '--')
        paths = {p.decode('utf-8') for p in raw.split(b'\0') if p}
        if not paths:
            return '无可判断的差异'
        for path in sorted(paths):
            if light(path):
                continue
            if path in ('Cargo.toml', 'Cargo.lock'):
                before, after = (git('show', f'{rev}:{path}') for rev in (start, end))
                pattern = (rb'(?m)(^\[workspace\.package\]\nversion = ")[^"]+' if path == 'Cargo.toml'
                           else rb'(?m)(^name = "owl(?:-[a-z0-9-]+)?"\nversion = ")[^"]+')
                if re.sub(pattern, rb'\1', before) == re.sub(pattern, rb'\1', after):
                    continue
            return '包含存储、安装、原生代码或未分类改动'
    except (subprocess.CalledProcessError, UnicodeDecodeError):
        return '无法确认完整历史差异'
    return ''


def plan(api, level, tag, head):
    """近期基线始终先验收。定期回归异常会要求候选重新通过全套历史检查。"""
    version, pin = previous(api, tag)
    bases = {version: pin}
    reason = '手动、定期或安装升级验收'
    if level == 'candidate':
        if not tag or int(tag[1:].split('.')[0]) != int(version.split('.')[0]):
            reason = '跨主版本'
        else:
            reason = historical_reason(pin, head)
        if not reason:
            runs = api('GET', '/actions/workflows/build.yml/runs?event=schedule&branch=main&per_page=1')
            latest = runs['workflow_runs']
            if latest and latest[0]['conclusion'] != 'success':
                reason = '最近一次周检未通过'
    if reason:
        for fixed, sha in compatibility.BASELINES.items():
            if tuple(map(int, fixed.split('.'))) <= tuple(map(int, version.split('.'))):
                bases.setdefault(fixed, sha)
    return compatibility.validate(bases), reason or '仅近期稳定版'


def main():
    """只在 Linux 范围检查时查询元数据，输出非敏感的基线、摘要和缓存分区。"""
    bases, reason = plan(publish.github, os.environ['LEVEL'], os.environ['TAG'], os.environ['GITHUB_SHA'])
    epoch = int(time.time()) // compatibility.LIFETIME
    with Path(os.environ['GITHUB_OUTPUT']).open('a', encoding='utf-8') as out:
        print('bases=' + json.dumps(bases, separators=(',', ':')), file=out)
        print('key=' + hashlib.sha256(json.dumps(bases, sort_keys=True).encode()).hexdigest(), file=out)
        print(f'prefix=owl-storage-{compatibility.fingerprint()}-{epoch}-', file=out)
    with Path(os.environ['GITHUB_STEP_SUMMARY']).open('a', encoding='utf-8') as summary:
        print(f'### 升级验收 · {reason}', file=summary)
        for version, pin in bases.items():
            print(f'- v{version} · `{pin}`', file=summary)


if __name__ == '__main__':
    main()
