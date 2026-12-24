"""在归档替换前检查体积。按目标平台统计安装包、应用和主程序大小。

@author Andersen
"""
import json
import os
from pathlib import Path
import zipfile

# 体积报告中三个独立指标的显示名称。
LABELS = {'archive': 'ZIP 下载', 'installed': '解压应用', 'binary': '主程序'}


def measure(path, root, product, platform):
    """按平台统计压缩包、安装内容和主程序的原始字节数。"""
    with zipfile.ZipFile(path) as package:
        files = {e.filename: e.file_size for e in package.infolist() if not e.is_dir()}
    if platform == 'macos-arm64':
        prefix = f'{root}/{product.name}.app/'
        exe = f'{prefix}Contents/MacOS/{product.binary}'
    elif platform == 'windows-x64':
        prefix = f'{root}/'
        exe = f'{prefix}{product.name}.exe'
    else:
        raise ValueError(f'未知构建平台 {platform}')
    if not files.get(exe):
        raise ValueError(f'归档缺少主程序 {exe}')
    return dict(archive=path.stat().st_size, installed=sum(size for name, size in files.items()
                                                           if name.startswith(prefix)), binary=files[exe])


def evaluate(measured, policy):
    """逐项比较整数阈值，显示精度不参与超限判断。"""
    rows = {}
    for key in LABELS:
        baseline = policy['baseline'][key]
        warn = policy['warn_percent']
        fail = policy.get('fail_percent')
        if baseline <= 0 or warn <= 0 or (fail is not None and fail <= warn):
            raise ValueError('无效的体积预算')
        size = measured[key]
        growth = 100 * (size - baseline)
        state = 'ok'
        if fail is not None and growth >= baseline * fail:
            state = 'error'
        elif growth >= baseline * warn:
            state = 'warning'
        rows[key] = dict(bytes=size, baseline_bytes=baseline, delta_percent=round(growth / baseline, 2),
                         status=state)
    return rows


def check(path, root, product, platform):
    """写入体积报告后再决定是否阻止替换现有归档。"""
    policy = json.loads((product.root / 'scripts/size_limits.json').read_text(encoding='utf-8'))[platform]
    rows = evaluate(measure(path, root, product, platform), policy)
    report = dict(artifact=root, platform=platform, policy=policy, metrics=rows)
    default_dist = path.parent == product.root / 'target/dist'
    directory = product.root / 'target/metrics' if default_dist else path.parent / 'metrics'
    output = directory / f'{root}.size.json'
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    summary = [f'### {root}', '', '| 项目 | 字节 | 基准字节 | 变化 | 状态 |', '| --- | ---: | ---: | ---: | --- |']
    for key, item in rows.items():
        state = item['status']
        delta = f"{item['delta_percent']:+.2f}%"
        summary.append(f"| {LABELS[key]} | {item['bytes']} | {item['baseline_bytes']} | {delta} | {state} |")
        if state != 'ok' and os.environ.get('GITHUB_ACTIONS') == 'true':
            print(f'::{state}::{root} {LABELS[key]} {delta.replace("%", "%25")}')
    text = '\n'.join(summary) + '\n\n'
    print(text)
    if default_dist and os.environ.get('GITHUB_STEP_SUMMARY') and os.environ.get('GITHUB_ACTIONS') == 'true':
        with Path(os.environ['GITHUB_STEP_SUMMARY']).open('a', encoding='utf-8') as dest:
            dest.write(text)
    if any(item['status'] == 'error' for item in rows.values()):
        raise ValueError(f'成品超过体积预算，请检查 {output}')
