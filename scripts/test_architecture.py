"""检查 Cargo 依赖边界，防止模型、数据库或付费策略渗入邮件与界面层。

@author Andersen
"""
import json
from pathlib import Path
import unittest

import licenses
import release


class ArchitectureTests(unittest.TestCase):
    """校验模块依赖方向、独立构建和公开流水线权限。"""
    @classmethod
    def setUpClass(cls):
        """从锁定的本地元数据建立排除开发依赖的模块图。"""
        data = json.loads(licenses.cargo('metadata', '--no-deps', '--format-version', '1'))
        cls.packages = {p['name']: p for p in data['packages'] if p['id'] in data['workspace_members']}
        cls.deps = {name: {d['name'] for d in p['dependencies'] if d['kind'] != 'dev'}
                    for name, p in cls.packages.items()}

    def test_adapters_are_isolated(self):
        """限制模型、网络与存储适配器的直接使用方。"""
        allowed = {
            'rig': {'owl-rig'}, 'reqwest': {'owl-rig', 'owl-oauth', 'owl-mail', 'owl-updater'}, 'owl-updater': {'owl-app'}, 'owl-oauth': {'owl-app'}, 'keyring': {'owl-security'},
            'tauri': {'owl-tauri'}, 'gpui-kit': {'owl-platform', 'owl-ui', 'owl-render'}, 'rusqlite': {'owl-storage', 'owl-security'}, 'chacha20poly1305': {'owl-security'},
            'owl-rig': {'owl'}, 'owl-desktop': {'owl'},
            'imap': {'owl-mail'}, 'lettre': {'owl-mail'},
        }
        for dependency, expected in allowed.items():
            with self.subTest(dependency=dependency):
                self.assertEqual({p for p, deps in self.deps.items() if dependency in deps}, expected)

    def test_official_is_self_contained(self):
        """所有源码路径与发行所需材料都必须位于客户端仓库内。"""
        root = release.ROOT
        for package in self.packages.values():
            for dep in package['dependencies']:
                if dep.get('path'):
                    self.assertTrue(Path(dep['path']).resolve().is_relative_to(root), dep['name'])
        self.assertEqual(self.deps['owl'] & self.packages.keys(),
                         {'owl-desktop', 'owl-rig'})
        self.assertEqual(self.deps['owl-desktop'] & self.packages.keys(),
                         {'owl-app', 'owl-tauri', 'owl-platform'})
        for source in release.OFFICIAL.sources().values():
            self.assertTrue(source.resolve().is_relative_to(root))
            self.assertNotIn('private', source.relative_to(root).parts)

    def test_build_cannot_publish_or_expose_desktop_config(self):
        """编译任务只读，普通验证和手动验收均不得加载桌面应用配置。"""
        workflow = (release.ROOT / '.github/workflows/build.yml').read_text(encoding='utf-8')
        # 仅 Linux 基线选择步骤使用临时只读令牌，不能传到测试驱动或编译任务。
        self.assertEqual(workflow.count('github.token'), 1)
        lookup = workflow.split('      - name: 锁定已发布稳定版与升级验收范围')[1].split('      - name:')[0]
        self.assertIn('GITHUB_TOKEN: ${{ github.token }}', lookup)
        self.assertIn('python3 scripts/upgrade_plan.py', lookup)
        for forbidden in ('contents: write', 'actions: write', 'gh release', 'refs/tags/', 'tags:'):
            self.assertNotIn(forbidden, workflow)
        self.assertEqual(workflow.count('secrets.'), 3)
        sign = workflow.split('      - name: 固定自签名打包 Owl')[1].split('      - name: 打包 Owl')[0]
        for gate in ["runner.os == 'macOS'", "github.event_name == 'push'", "github.ref == 'refs/heads/main'",
                     "github.repository == 'syngtu-com/owl'", "!github.event.repository.private",
                     "needs.plan.outputs.tag != ''", 'secrets.OWL_MACOS_P12 ', 'secrets.OWL_MACOS_P12_PASSWORD',
                     'vars.OWL_MACOS_SELF_SIGN_SHA1', 'python -I scripts/sign_macos_ci.py']:
            self.assertIn(gate, sign)
        self.assertIn("'macos-signing' || 'build-checks'", workflow)
        official = workflow.split('      - name: 构建正式版')[1].split('      - name: 安装 macOS 镜像布局工具')[0]
        for gate in ["github.event_name == 'push'", "github.ref == 'refs/heads/main'",
                     "github.repository == 'syngtu-com/owl'", "!github.event.repository.private",
                     "needs.plan.outputs.tag != ''", 'secrets.OWL_GOOGLE_CLIENT_SECRET']:
            self.assertIn(gate, official)
        for gate in ['vars.OWL_MICROSOFT_CLIENT_ID', 'compile_release.py --official']:
            self.assertIn(gate, official)
            self.assertEqual(workflow.count(gate), 1)
        self.assertNotIn('workflow_call:', workflow)
        self.assertIn('needs: [plan, build]', workflow)
        self.assertIn('python3 scripts/candidate.py plan', workflow)
        self.assertIn('python3 scripts/release.py checksums', workflow)
        self.assertIn('candidate-${{ needs.plan.outputs.tag }}-${{ github.sha }}-${{ github.run_attempt }}', workflow)
        self.assertIn('Owl-v', workflow)
        self.assertEqual(release.OFFICIAL.identifier, 'com.owl.desktop')
        self.assertEqual(release.OFFICIAL.data_env, 'OWL_DATA_DIR')
        self.assertEqual(release.DEVELOPMENT.identifier, 'com.owl.desktop.development')
        self.assertEqual(release.DEVELOPMENT.data_env, 'OWL_DEVELOPMENT_DATA_DIR')
        self.assertFalse(self.packages['owl']['features'])

    def test_mail_and_manual_tasks_do_not_require_ai(self):
        """基础收发、手动待办与凭据管理不得依赖模型服务。"""
        for root in ['owl-core', 'owl-mail', 'owl-tasks', 'owl-security']:
            deps = self.deps[root] & self.packages.keys()
            allowed = {'owl-core', 'owl-sandbox'} if root == 'owl-mail' else {'owl-core'}
            self.assertTrue(deps <= allowed, (root, deps))
        self.assertFalse(self.deps['owl-sandbox'] & self.packages.keys())
        self.assertIn('owl-sandbox', self.deps['owl-mail'])
        self.assertEqual(self.deps['owl-oauth'] & self.packages.keys(), {'owl-security', 'owl-core'})
        self.assertEqual(self.deps['owl-ui'] & self.packages.keys(), {'owl-app', 'owl-render'})
        self.assertEqual(self.deps['owl-render'], {'owl-core', 'gpui-kit', 'markdown', 'unicode-segmentation'})
        self.assertFalse(self.deps['owl-core'] & self.packages.keys())

    def test_tools_skills_and_workflows_have_no_send_or_provider_adapter(self):
        """递归检查自动化模块无法经间接依赖获得投递或模型适配器。"""
        self.assertEqual(self.deps['owl-tools'] & self.packages.keys(), {'owl-core', 'owl-tasks'})
        for name in ['owl-tools', 'owl-skills', 'owl-workflow']:
            pending = [name]
            seen = set()
            while pending:
                dep = pending.pop()
                seen.add(dep)
                pending.extend((self.deps[dep] & self.packages.keys()) - seen)
            self.assertFalse(seen & {'owl-mail', 'owl-security', 'owl-rig', 'owl-ui', 'owl-render'}, name)

    def test_workspace_licenses_and_version(self):
        """本地包共用版本和许可，不能被误计为第三方组件。"""
        hashes = licenses.fingerprints(release.ROOT)
        text = (release.ROOT / licenses.OUTPUT).read_text(encoding='utf-8')
        version = release.project_version()
        for name, package in self.packages.items():
            with self.subTest(package=name):
                self.assertEqual(package['version'], version)
                self.assertEqual(package['publish'], [])
                self.assertEqual((Path(package['manifest_path']).parent / package['license_file']).resolve(), release.ROOT / 'LICENSE')
                self.assertNotIn(f'\n{name} {version} |', text)
                if name != 'owl':
                    self.assertIn(f'crates/{name}/Cargo.toml', hashes)
