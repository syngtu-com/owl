"""识别发版提交，在标签工作流中只选择同一提交已验收的正式产物。

@author Andersen
"""
import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import subprocess

import ci_plan
import publish
import release
from publish import require

# 旧版标签按其原有工作流发布，禁止将调试验证结果提升为正式包。
LAST_LEGACY = (1, 0, 3)
# 已启动的旧候选按其原有步骤复核，避免本地更新阻止 v2.0.4 交接。
LAST_FIXED_UPGRADE = (2, 0, 4)
# 固定目标工作流和两个平台必须成功的安装包验收步骤。
WORKFLOW = '.github/workflows/build.yml'
ACCEPTANCE = {
    'macos-arm64': '通过真实 DMG 验证 macOS 升级',
    'windows-x64': '从 Windows 验收包启动并核对程序身份',
}


def candidate_tag(event, payload, version, pin, tagged_commit):
    """仅当官方主分支正常推送的提交首行是版本号时准备候选包。"""
    repo = payload.get('repository', {})
    head = payload.get('head_commit') or {}
    if (event != 'push' or repo.get('full_name') != publish.PUBLIC or
            repo.get('private') is not False or payload.get('ref') != 'refs/heads/main' or
            payload.get('forced') is not False or payload.get('deleted') is not False):
        return ''
    title = head.get('message', '').partition('\n')[0].strip()
    match = re.fullmatch(r'v(\d+)\.(\d+)\.(\d+)(?:-[-.a-zA-Z0-9]+)?', title)
    if not match or tuple(map(int, match.groups())) <= LAST_LEGACY:
        return ''
    publish.metadata(title, pin)
    release.check_tag(version, title)
    require(head.get('id') == payload.get('after') == pin, '候选提交与触发事件不一致')
    # 发版后沿用相同版本号的维护提交只跑日常验证。允许原提交的超时重试。
    if tagged_commit and tagged_commit != pin:
        return ''
    require(publish.RELEASE_NOTES.get(title, '').strip(), '请先补齐本版本发布说明')
    return title


def select(api, tag, pin):
    """按完整提交号查询唯一的主分支运行，拒绝其他来源、未完成的验收及过期产物。"""
    publish.metadata(tag, pin)
    data = api('GET', f'/actions/workflows/build.yml/runs?event=push&branch=main&head_sha={pin}')
    runs = data['workflow_runs']
    require(data['total_count'] == len(runs) == 1, '缺少唯一的 main 候选运行，请检查提交与工作流')
    run = runs[0]
    repo = run['repository']
    require(repo['full_name'] == publish.PUBLIC and repo['private'] is False and
            run['head_repository']['id'] == repo['id'] and run['path'] == WORKFLOW and
            run['event'] == 'push' and run['head_branch'] == 'main' and run['head_sha'] == pin and
            run['head_commit']['message'].partition('\n')[0].strip() == tag and
            run['status'] == 'completed' and run['conclusion'] == 'success',
            '候选来源不匹配或验证尚未通过')
    run_id, attempt = run['id'], run['run_attempt']
    require(isinstance(run_id, int) and run_id > 0 and isinstance(attempt, int) and attempt > 0,
            '无效的工作流运行编号')
    path = f'/actions/runs/{run_id}'
    jobs = api('GET', path + '/jobs?filter=latest&per_page=100')['jobs']
    version = tuple(map(int, tag[1:].partition('-')[0].split('.')))
    upgrade = ('校验从 v1.0.6 升级及草稿回写' if version <= LAST_FIXED_UPGRADE
               else '校验分级升级、草稿回写与重开')
    for name in [*ACCEPTANCE, 'candidate']:
        matches = [job for job in jobs if job['name'] == name]
        require(len(matches) == 1 and matches[0]['conclusion'] == 'success' and
                matches[0]['head_sha'] == pin, f'{name} 未通过同一提交验收')
        if name in ACCEPTANCE:
            passed = {s['name'] for s in matches[0]['steps'] if s['conclusion'] == 'success'}
            package = '固定自签名打包 Owl' if name == 'macos-arm64' else '打包 Owl'
            require({upgrade, '构建正式版', package, ACCEPTANCE[name], '保存验收产物'} <= passed,
                    f'{name} 未完成正式编译和安装包验收')
    # 单平台重试可以沿用另一平台的成功作业，只允许本次汇总生成的产物。
    name = f'candidate-{tag}-{pin}-{attempt}'
    items = api('GET', path + '/artifacts?name=' + name)['artifacts']
    require(len(items) == 1 and items[0]['name'] == name, '缺少唯一候选产物，请重跑该提交的验证')
    artifact = items[0]
    origin = artifact['workflow_run']
    require(origin['id'] == run_id and origin['head_sha'] == pin and
            origin['head_branch'] == 'main' and origin['repository_id'] == repo['id'] and
            origin['head_repository_id'] == repo['id'], '候选产物来源错误')
    require(artifact['expired'] is False and
            datetime.fromisoformat(artifact['expires_at'].replace('Z', '+00:00')) >
            datetime.now(timezone.utc), '候选产物已过期，请重跑同一提交的完整验证')
    require(isinstance(artifact['id'], int) and artifact['id'] > 0 and
            re.fullmatch('sha256:[0-9a-f]{64}', artifact.get('digest') or ''),
            '缺少候选产物编号或 SHA-256')
    print(f"已锁定运行 {run_id}，产物 {artifact['id']}，摘要 {artifact['digest']}")
    return {'run_id': run_id, 'artifact_id': artifact['id']}


def main():
    """准备阶段不访问网络，查询阶段只读 Actions 元数据并输出固定编号。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mode', choices=('plan', 'select'))
    args = parser.parse_args()
    pin = os.environ['GITHUB_SHA']
    version = release.project_version()
    if args.mode == 'plan':
        payload = json.loads(Path(os.environ['GITHUB_EVENT_PATH']).read_text(encoding='utf-8'))
        tagged = subprocess.check_output(
            ['git', 'tag', '--list', '--format=%(objectname)', 'v' + version],
            cwd=publish.ROOT, text=True).strip()
        event = os.environ['GITHUB_EVENT_NAME']
        tag = candidate_tag(event, payload, version, pin, tagged)
        level = ci_plan.scope(event, payload, pin, tag)
        outputs = {'tag': tag, 'level': level}
        summary = f"Owl · {ci_plan.LABELS[level]} · {tag or pin[:7]}"
        print(summary)
        if os.environ.get('GITHUB_STEP_SUMMARY'):
            with Path(os.environ['GITHUB_STEP_SUMMARY']).open('a', encoding='utf-8') as notes:
                print(f'### {summary}', file=notes)
    else:
        tag = os.environ['GITHUB_REF_NAME']
        release.check_tag(version, tag)
        outputs = select(publish.github, tag, pin)
    with Path(os.environ['GITHUB_OUTPUT']).open('a', encoding='utf-8') as output:
        for key, value in outputs.items():
            print(f'{key}={value}', file=output)


if __name__ == '__main__':
    main()
