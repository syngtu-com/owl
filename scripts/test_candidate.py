"""离线验证发版候选识别、来源核验和单平台重新排队后的复用。

@author Andersen
"""
from copy import deepcopy
from functools import partial
import unittest
from unittest.mock import patch

import candidate
import publish

# 使用虚构的下一版和提交，避免测试依赖真实发行记录。
TAG = 'v9.2.1'
PIN = 'a' * 40
REPO = dict(full_name=publish.PUBLIC, id=123, private=False)
HEAD = dict(message=TAG + '\n\n修复：测试', id=PIN)


class CandidateTests(unittest.TestCase):
    """全部事件和 API 响应均为模拟数据，不读环境令牌。"""

    def test_plan_only_accepts_intended_release(self):
        """普通分支、旧版本、手动验收和合并请求不能加载正式参数。"""
        event = dict(ref='refs/heads/main', repository=REPO, head_commit=HEAD,
                     forced=False, deleted=False, after=PIN)
        plan = partial(candidate.candidate_tag, tagged_commit='')
        with patch.dict(publish.RELEASE_NOTES, {TAG: '本次变更'}):
            self.assertEqual(plan('push', event, TAG[1:], PIN), TAG)
            self.assertEqual(plan('push', event, TAG[1:], PIN, tagged_commit=PIN), TAG)
            self.assertEqual(plan('push', event, TAG[1:], PIN, tagged_commit='b' * 40), '')
            for kind in ['pull_request', 'workflow_dispatch', 'workflow_call']:
                self.assertEqual(plan(kind, event, TAG[1:], PIN), '')
            for change in [dict(repository=dict(REPO, full_name='test/fork')),
                           dict(repository=dict(REPO, private=True)), dict(forced=True),
                           dict(deleted=True), dict(ref='refs/tags/' + TAG),
                           dict(ref='refs/heads/dev'), dict(head_commit=None),
                           dict(head_commit=dict(HEAD, message='调整样式')),
                           dict(head_commit=dict(HEAD, message='v1.0.3'))]:
                self.assertEqual(plan('push', dict(event, **change), TAG[1:], PIN), '')
            with self.assertRaisesRegex(ValueError, '不一致'):
                plan('push', event, '9.2.0', PIN)
            with self.assertRaisesRegex(ValueError, '事件'):
                plan('push', dict(event, after='b' * 40), TAG[1:], PIN)
        with patch.dict(publish.RELEASE_NOTES, {}, clear=True):
            with self.assertRaisesRegex(ValueError, '说明'):
                plan('push', event, TAG[1:], PIN)

    def fixture(self):
        """Windows 保留第一次成功结果，macOS 及汇总步骤第二次成功。"""
        run = dict(id=71, run_attempt=2, repository=REPO, head_repository=REPO,
                   path='.github/workflows/build.yml', event='push', head_commit=HEAD,
                   head_sha=PIN, head_branch='main', status='completed', conclusion='success')
        jobs = [dict(name='candidate', conclusion='success', head_sha=PIN, run_attempt=2)]
        for name, test in candidate.ACCEPTANCE.items():
            package = '固定自签名打包 Owl' if name == 'macos-arm64' else '打包 Owl'
            steps = [dict(name=s, conclusion='success')
                     for s in ('校验分级升级、草稿回写与重开', '构建正式版', package, test, '保存验收产物')]
            jobs.append(dict(name=name, conclusion='success', steps=steps, head_sha=PIN,
                             run_attempt=1 if name == 'windows-x64' else 2))
        origin = dict(id=71, repository_id=123, head_repository_id=123,
                      head_branch='main', head_sha=PIN)
        artifact = dict(name=f'candidate-{TAG}-{PIN}-2', id=82, workflow_run=origin,
                        digest='sha256:' + 'b' * 64, expired=False, expires_at='2099-01-01T00:00:00Z')
        return deepcopy((run, jobs, artifact))

    def resolve(self, run, jobs, artifact, count=1, tag=TAG):
        """只允许查询指定工作流、提交、作业和有确切名称的归档。"""
        responses = {
            f'/actions/workflows/build.yml/runs?event=push&branch=main&head_sha={PIN}':
                dict(total_count=count, workflow_runs=[run] * count),
            '/actions/runs/71/jobs?filter=latest&per_page=100': dict(jobs=jobs),
            f'/actions/runs/71/artifacts?name=candidate-{tag}-{PIN}-2':
                dict(artifacts=[artifact] if artifact else []),
        }

        def api(method, path):
            """任何写入、跨提交或宽泛查询都应导致测试失败。"""
            self.assertEqual(method, 'GET')
            return responses[path]

        return candidate.select(api, tag, PIN)

    def test_existing_204_handoff(self):
        """旧候选仍可交接，后续版本必须有成功的双平台分级验收。"""
        run, jobs, artifact = self.fixture()
        for job in jobs[1:]:
            job['steps'][0]['name'] = '校验从 v1.0.6 升级及草稿回写'
        with self.assertRaises(ValueError):
            self.resolve(run, jobs, artifact)
        run['head_commit']['message'] = 'v2.0.4\n\n[RELEASE] 已有候选'
        artifact['name'] = f'candidate-v2.0.4-{PIN}-2'
        self.assertEqual(self.resolve(run, jobs, artifact, tag='v2.0.4')['artifact_id'], 82)

    def test_retry_reuses_other_platform(self):
        """完整验收后只输出不可变运行及产物编号。"""
        self.assertEqual(self.resolve(*self.fixture()), {'run_id': 71, 'artifact_id': 82})

    def test_run_origin_and_status(self):
        """禁止选择最近一次其他构建或把手动验收包用于正式发布。"""
        for count in (0, 2):
            with self.assertRaises(ValueError):
                self.resolve(*self.fixture(), count=count)
        for change in [dict(event='workflow_dispatch'), dict(event='pull_request'),
                       dict(head_branch='dev'), dict(head_sha='c' * 40), dict(path='other.yml'),
                       dict(head_repository=dict(id=321)), dict(conclusion='failure'),
                       dict(status='in_progress'), dict(head_commit=dict(message='普通提交'))]:
            run, jobs, artifact = self.fixture()
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.resolve(dict(run, **change), jobs, artifact)

    def test_incomplete_or_debug_build(self):
        """成功的调试任务、取消的运行及缺少汇总的运行均须拒绝。"""
        run, jobs, artifact = self.fixture()
        for index in range(len(jobs)):
            with self.assertRaises(ValueError):
                self.resolve(run, jobs[:index] + jobs[index+1:], artifact)
            other = deepcopy(jobs)
            other[index]['conclusion'] = 'cancelled'
            with self.assertRaises(ValueError):
                self.resolve(run, other, artifact)
        for index in (1, 2):
            for step in range(len(jobs[index]['steps'])):
                other = deepcopy(jobs)
                other[index]['steps'][step]['conclusion'] = 'skipped'
                with self.assertRaises(ValueError):
                    self.resolve(run, other, artifact)

    def test_wrong_expired_or_missing_artifact(self):
        """不同尝试、来源错误、过期或无摘要时不允许降级重编。"""
        run, jobs, artifact = self.fixture()
        with self.assertRaises(ValueError):
            self.resolve(run, jobs, None)
        for change in [dict(expired=True), dict(expires_at='2020-01-01T00:00:00Z'),
                       dict(digest=None), dict(name=f'candidate-{TAG}-{PIN}-1'),
                       dict(id=0), dict(workflow_run=dict(artifact['workflow_run'], id=72)),
                       dict(workflow_run=dict(artifact['workflow_run'], head_sha='c' * 40)),
                       dict(workflow_run=dict(artifact['workflow_run'], head_repository_id=321))]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.resolve(run, jobs, dict(artifact, **change))
