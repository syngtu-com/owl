"""所有请求均通过本地替身执行，测试不得访问远端。

@author Andersen
"""
import hashlib
from io import BytesIO
from urllib.error import HTTPError
import tempfile
import unittest
import zipfile
from pathlib import Path

import publish
import release

# 本仓库独立提供两个平台的打包与验收入口。
CLIENT = publish.ROOT
# 发布验证始终以正式应用的文件清单为准。
PRODUCT = release.OFFICIAL


class GitHub:
    """仅在内存中模拟标签、草稿和附件的状态变化。"""
    def __init__(self, tag, pin):
        """保存待发布版本，并从已创建标签且尚无草稿的场景开始。"""
        # 本次模拟接收的轻量版本标签。
        self.tag = tag
        # 标签指向的完整源码提交号。
        self.pin = pin
        # 提交相对主分支的比较结果。
        self.status = 'ahead'
        # 模拟标签引用，可在测试中移除或替换。
        self.ref = {'object': {'type': 'commit', 'sha': pin}}
        # 分页查询返回的历史草稿。
        self.drafts = []
        # 创建后的草稿状态。
        self.release = None
        # 成功接收的附件及摘要。
        self.uploads = []
        # 模拟远端摘要错误。
        self.bad_upload = False
        # 仅在发布成功后设为真。
        self.visible = False

    def __call__(self, method, path, data=None):
        """模拟受支持的请求路径，未预期的写入直接使测试失败。"""
        if method == 'GET':
            if path == '':
                return {'full_name': 'syngtu-com/owl', 'private': False}
            if path == f'/compare/{self.pin}...main':
                return {'status': self.status, 'base_commit': {'sha': self.pin}}
            if path == '/git/ref/tags/' + self.tag:
                return self.ref
            if path == '/releases/tags/' + self.tag:
                return self.release
            if path.startswith('/releases?'):
                offset = (int(path.split('page=')[-1]) - 1) * 100
                return self.drafts[offset:offset + 100]
            if path == '/releases/123':
                return dict(self.release, assets=self.uploads)
        if method == 'POST':
            if path == '/releases':
                assert data['draft'] and data['tag_name'] == self.tag
                assert 'target_commitish' not in data
                self.release = dict(data, id=123)
                return self.release
            if path == '/releases/123/assets?name=' + data.name:
                digest = hashlib.sha256(data.read_bytes()).hexdigest()
                entry = dict(name=data.name, size=data.stat().st_size, state='uploaded',
                             digest='sha256:' + ('wrong' if self.bad_upload else digest))
                self.uploads.append(entry)
                return entry
        if method == 'PATCH' and path == '/releases/123':
            assert len(self.uploads) == 9 and data == {'draft': False}
            self.visible = True
            return dict(self.release, **data)
        raise AssertionError((method, path))


class PublishTests(unittest.TestCase):
    """通过本地模拟验证发布流程的拒绝条件和授权隔离。"""
    def setUp(self):
        """在临时目录创建两个平台的最小归档和校验清单。"""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        # 本轮测试独占的临时工程。
        self.root = Path(tmp.name)
        # 两个平台共用的临时交付目录。
        self.dist = self.root / 'target/dist'
        self.dist.mkdir(parents=True)
        # 使用当前版本号和模拟提交号。
        self.tag, self.pin = publish.metadata('v' + release.project_version(PRODUCT), 'a' * 40)
        # 只记录内存操作的接口替身。
        self.api = GitHub(self.tag, self.pin)
        self.assertEqual(self.tag, 'v' + release.project_version(PRODUCT))
        for target, exe in [('macos-arm64', 'Owl.app/Contents/MacOS/owl'), ('windows-x64', 'Owl.exe')]:
            base = f'Owl-{self.tag}-{target}'
            with zipfile.ZipFile(self.dist / (base + '.zip'), 'w') as bundle:
                bundle.writestr(base + '/' + exe, b'fixture')
                bundle.write(CLIENT / 'DISTRIBUTION.md', base + '/README.md')
                bundle.writestr(base + '/source.rev', self.pin)
                bundle.write(CLIENT / 'assets/owl.png', base + '/assets/owl.png')
                if target == 'macos-arm64':
                    for asset in ('Info.plist', '_CodeSignature/CodeResources', 'Resources/Owl-0123456789ab.icns'):
                        bundle.writestr(base + '/Owl.app/Contents/' + asset, b'fixture')
                else:
                    for dll in publish.RUNTIME:
                        bundle.writestr(base + '/' + dll, b'fixture')
                for folder in (['', 'Owl.app/Contents/Resources/'] if target == 'macos-arm64' else ['']):
                    for name, source in PRODUCT.sources().items():
                        bundle.write(source, base + '/' + folder + name)
        (self.dist / f'Owl-{self.tag}-macos-arm64.dmg').write_bytes(b'koly' + bytes(508))
        (self.dist / f'Owl-{self.tag}-windows-x64-setup.exe').write_bytes(
            b'MZ' + bytes(58) + (64).to_bytes(4, 'little') + b'PE\0\0')
        for package in list(self.dist.iterdir()):
            release.write_digest(package)
        release.write_checksums(self.dist, self.tag[1:], PRODUCT)
        # 通过本地验收的两个安装包和摘要清单。
        self.files = publish.assets(self.root, self.tag, self.pin)

    def test_replaced_materials_fail_even_with_fresh_checksums(self):
        """同时替换应用内外的同名材料并重算摘要，仍须在创建草稿前拒绝。"""
        for path, name, error in [(self.files[0], 'LICENSE', '随包材料'),
                                  (self.files[1], 'assets/owl.png', '随包图标')]:
            with self.subTest(name=name):
                with zipfile.ZipFile(path) as archive:
                    files = [(item, archive.read(item)) for item in archive.infolist()]
                with zipfile.ZipFile(path, 'w') as archive:
                    for item, data in files:
                        if item.filename in {path.stem + '/' + name,
                                             path.stem + '/Owl.app/Contents/Resources/' + name}:
                            data = b'changed'
                        archive.writestr(item, data)
                release.write_digest(path)
                release.write_checksums(self.dist, self.tag[1:], PRODUCT)
                with self.assertRaisesRegex(ValueError, error):
                    publish.assets(self.root, self.tag, self.pin)
                with zipfile.ZipFile(path, 'w') as archive:
                    for item, data in files:
                        archive.writestr(item, data)
                release.write_digest(path)

    def test_draft_then_exact_assets_then_public(self):
        """仅在全部附件核对通过后才将草稿公开。"""
        publish.publish(self.api, self.tag, self.pin, self.files)
        self.assertTrue(self.api.visible)
        self.assertNotIn('target_commitish', self.api.release)
        self.assertEqual([a['name'] for a in self.api.uploads], [f.name for f in self.files])
        self.assertIn(self.pin, self.api.release['body'])
        self.assertIn('Apple Developer ID', self.api.release['body'])
        for file in [*self.files[:4], self.files[-1]]:
            self.assertIn(f'/releases/download/{self.tag}/{file.name})', self.api.release['body'])

    def test_wrong_tag_release_or_unmerged_source_blocks_writes(self):
        """同名版本或未合入的源码提交必须阻止写入。"""
        for field, value in [('ref', None), ('ref', {'object': {'type': 'commit', 'sha': 'b' * 40}}),
                             ('ref', {'object': {'type': 'tag', 'sha': self.pin}}),
                             ('drafts', [{'tag_name': 'v0.1.0'}] * 100 + [{'tag_name': self.tag}]),
                             ('release', {}), ('status', 'diverged')]:
            api = GitHub(self.tag, self.pin)
            setattr(api, field, value)
            with self.assertRaises(ValueError):
                publish.publish(api, self.tag, self.pin, self.files)
            self.assertFalse(api.visible or api.uploads)
            if field != 'release':
                self.assertIsNone(api.release)

    def test_tag_lost_while_checking_conflicts(self):
        """在检查草稿期间失去标签时不得向 GitHub 发送创建请求。"""
        def deleted(method, path, data=None):
            """只删除模拟引用。"""
            result = self.api(method, path, data)
            if path.startswith('/releases?'):
                self.api.ref = None
            return result

        with self.assertRaisesRegex(ValueError, '标签'):
            publish.publish(deleted, self.tag, self.pin, self.files)
        self.assertIsNone(self.api.release)

    def test_tag_moved_during_draft_creation(self):
        """创建草稿后发现标签已移动，保留草稿并停止上传。"""
        def moved(method, path, data=None):
            """模拟草稿创建时远端标签发生变化。"""
            result = self.api(method, path, data)
            if method == 'POST' and path == '/releases':
                self.api.ref = {'object': {'type': 'commit', 'sha': 'b' * 40}}
            return result

        with self.assertRaisesRegex(ValueError, '标签'):
            publish.publish(moved, self.tag, self.pin, self.files)
        self.assertTrue(self.api.release['draft'])
        self.assertFalse(self.api.uploads or self.api.visible)

    def test_stable_release_cannot_become_prerelease(self):
        """禁止将已审查的稳定版以预发布状态公开。"""
        def changed(method, path, data=None):
            """模拟上传期间修改草稿的预发布标志。"""
            result = self.api(method, path, data)
            if method == 'GET' and path == '/releases/123':
                result['prerelease'] = True
            return result

        with self.assertRaisesRegex(ValueError, '草稿内容异常'):
            publish.publish(changed, self.tag, self.pin, self.files)
        self.assertFalse(self.api.visible)

    def test_tag_changed_after_verification(self):
        """上传后最后读取草稿时若标签已变，不能公开。"""
        def changed(method, path, data=None):
            """模拟最终读取草稿时的竞态。"""
            result = self.api(method, path, data)
            if method == 'GET' and path == '/releases/123':
                self.api.ref = None
            return result

        with self.assertRaisesRegex(ValueError, '标签'):
            publish.publish(changed, self.tag, self.pin, self.files)
        self.assertFalse(self.api.visible)

    def test_github_error_redaction(self):
        """识别授权和限流错误，未知响应、敏感字段及无效请求编号不出现在日志中。"""
        headers = {'X-GitHub-Request-Id': 'ABCD:1234', 'Authorization': 'secret',
                   'X-Accepted-GitHub-Permissions': 'contents=write,workflows=write'}
        body = b'{"message":"Resource not accessible by integration","debug":"secret"}'
        reason = publish.github_error(HTTPError('https://example.invalid', 403, '', headers, BytesIO(body)))
        for text in ['integration', 'workflows=write', 'ABCD:1234']:
            self.assertIn(text, reason)
        self.assertNotIn('secret', reason)
        headers = {'X-GitHub-Request-Id': 'secret', 'X-RateLimit-Remaining': '0'}
        reason = publish.github_error(HTTPError('', 403, '', headers, BytesIO(b'secret')))
        self.assertIn('限流', reason)
        self.assertNotIn('secret', reason)

    def test_upload_failure_stays_draft(self):
        """上传摘要不符时保留草稿供人工复查。"""
        self.api.bad_upload = True
        with self.assertRaises(ValueError):
            publish.publish(self.api, self.tag, self.pin, self.files)
        self.assertFalse(self.api.visible)
        self.assertTrue(self.api.release['draft'])

    def test_changed_draft_is_never_published(self):
        """草稿中的同名附件在上传后遭到替换，必须停止发布。"""
        def changed(method, path, data=None):
            """模拟服务器返回与成功上传时不同的安装器摘要。"""
            result = self.api(method, path, data)
            if method == 'GET' and path == '/releases/123':
                result['assets'][2]['digest'] = 'sha256:' + '0' * 64
            return result

        with self.assertRaisesRegex(ValueError, '草稿内容异常'):
            publish.publish(changed, self.tag, self.pin, self.files)
        self.assertFalse(self.api.visible)

    def test_no_unexpected_assets_or_hash_drift(self):
        """额外文件或过期校验值均不得进入发布流程。"""
        extra = self.dist / 'notes.txt'
        extra.touch()
        with self.assertRaises(ValueError):
            publish.assets(self.root, self.tag, self.pin)
        extra.unlink()
        self.files[-1].write_text('invalid')
        with self.assertRaisesRegex(ValueError, 'SHA-256'):
            publish.assets(self.root, self.tag, self.pin)

    def test_reject_internal_source_even_with_fresh_checksums(self):
        """重新计算摘要不能让夹带的内部源码通过白名单。"""
        with zipfile.ZipFile(self.files[0], 'a') as archive:
            archive.writestr(self.files[0].stem + '/src/policy.rs', 'internal')
        release.write_digest(self.files[0])
        release.write_checksums(self.dist, self.tag[1:], PRODUCT)
        with self.assertRaisesRegex(ValueError, '未审核文件'):
            publish.assets(self.root, self.tag, self.pin)

    def test_reject_mismatched_installer(self):
        """单项摘要与原生文件头分别校验，不能靠改写总表通过。"""
        for path in self.files[2:4]:
            with self.subTest(name=path.name):
                original = path.read_bytes()
                path.write_bytes(b'invalid')
                with self.assertRaisesRegex(ValueError, '平台摘要'):
                    release.write_checksums(self.dist, self.tag[1:], PRODUCT)
                release.write_digest(path)
                release.write_checksums(self.dist, self.tag[1:], PRODUCT)
                with self.assertRaisesRegex(ValueError, '格式异常'):
                    publish.assets(self.root, self.tag, self.pin)
                path.write_bytes(original)
                release.write_digest(path)

    def test_unlisted_vendor_license_is_rejected(self):
        """第三方目录只接受已明确审核的许可文件。"""
        for path in self.files[:2]:
            with zipfile.ZipFile(path, 'a') as archive:
                archive.writestr(path.stem + '/vendor/unknown/LICENSE', b'unreviewed')
            with self.assertRaisesRegex(ValueError, '未审核文件'):
                publish.check_zip(path, self.pin, path == self.files[0])

    def test_revision_and_terms_are_required(self):
        """即使文件齐全也不得发布其他提交的包或使用浮动引用。"""
        with self.assertRaises(ValueError):
            publish.metadata(self.tag, 'main')
        with self.assertRaisesRegex(ValueError, '源码版本'):
            publish.check_zip(self.files[0], 'b' * 40, True)
        self.assertEqual(set(PRODUCT.sources()), set(publish.DOCUMENTS))

    def test_reject_missing_runtime_and_duplicate_names(self):
        """即使重新生成摘要，也不能交付缺少运行库或路径冲突的包。"""
        target = self.files[1]
        partial = self.root / target.name
        with zipfile.ZipFile(target) as source, zipfile.ZipFile(partial, 'w') as output:
            for name in source.namelist():
                if not name.endswith('/msvcp140.dll'):
                    output.writestr(name, source.read(name))
        with self.assertRaisesRegex(ValueError, '运行库'):
            publish.check_zip(partial, self.pin, False)
        with zipfile.ZipFile(target, 'a') as archive:
            archive.writestr(target.stem + '/MSVCP140.dll', b'duplicate')
        with self.assertRaisesRegex(ValueError, '路径'):
            publish.check_zip(target, self.pin, False)

    def test_event_gate_and_isolated_token(self):
        """只允许官方仓库新建标签，写权限限于受保护的发布作业。"""
        event = dict(repository=dict(full_name=publish.PUBLIC, private=False), after=self.pin,
                     ref='refs/tags/' + self.tag, created=True, deleted=False)
        publish.check_event(event, self.tag, self.pin)
        for change in [dict(created=False), dict(deleted=True), dict(ref='refs/heads/main'),
                       dict(after='b' * 40), dict(forced=True),
                       dict(repository=dict(full_name='example/fork', private=False)),
                       dict(repository=dict(full_name=publish.PUBLIC, private=True))]:
            with self.assertRaises(ValueError):
                publish.check_event(dict(event, **change), self.tag, self.pin)
        workflow = (CLIENT / '.github/workflows/release.yml').read_text(encoding='utf-8')
        build, deploy = workflow.split('\n  publish:\n')
        self.assertIn('actions: read', build)
        self.assertIn('python3 scripts/candidate.py select', build)
        self.assertIn('run-id: ${{ steps.candidate.outputs.run_id }}', build)
        self.assertIn('artifact-ids: ${{ steps.candidate.outputs.artifact_id }}', build)
        self.assertIn('artifact-ids: ${{ needs.source.outputs.verified }}', deploy)
        self.assertEqual(workflow.count('digest-mismatch: error'), 2)
        for forbidden in ['build.yml', 'compile_release', 'release.py package', 'cargo build',
                          'secrets.', 'runs-on: macos', 'runs-on: windows']:
            self.assertNotIn(forbidden, workflow)
        self.assertNotIn('contents: write', build)
        self.assertIn('environment: public-release', deploy)
        self.assertIn("github.event_name == 'push'", deploy)
        self.assertIn('git merge-base --is-ancestor', build)
        self.assertEqual(deploy.count('contents: write'), 1)
        self.assertEqual(deploy.count('github.token'), 1)
        self.assertNotIn('secrets.', deploy)

    def test_tag_move_keeps_release_as_draft(self):
        """上传期间标签被移动时，禁止将已建草稿公开。"""
        def moved(method, path, data=None):
            """模拟上传第一个文件后标签被删除。"""
            result = self.api(method, path, data)
            if self.api.uploads:
                self.api.ref = None
            return result

        with self.assertRaisesRegex(ValueError, '标签'):
            publish.publish(moved, self.tag, self.pin, self.files)
        self.assertFalse(self.api.visible)
        self.assertTrue(self.api.release['draft'])
