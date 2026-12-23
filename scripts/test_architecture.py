"""检查 Cargo 依赖边界，防止模型、数据库或付费策略渗入邮件与界面层。"""
import json
from pathlib import Path
import unittest

import licenses
import release


class ArchitectureTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        data = json.loads(licenses.cargo('metadata', '--no-deps', '--format-version', '1'))
        cls.packages = {p['name']: p for p in data['packages'] if p['id'] in data['workspace_members']}
        cls.deps = {name: {d['name'] for d in p['dependencies'] if d['kind'] != 'dev'}
                    for name, p in cls.packages.items()}

    def test_adapters_are_isolated(self):
        allowed = {
            'rig': {'owl-rig'}, 'reqwest': {'owl-rig', 'owl-oauth', 'owl-mail'}, 'owl-oauth': {'owl-app'}, 'keyring': {'owl-security'},
            'gpui-kit': {'owl-desktop', 'owl-platform', 'owl-ui'}, 'rusqlite': {'owl-storage', 'owl-security'}, 'chacha20poly1305': {'owl-security'},
            'owl-rig': {'owl'}, 'owl-license': {'owl', 'owl-app', 'owl-desktop'}, 'owl-desktop': {'owl'},
            'imap': {'owl-mail'}, 'lettre': {'owl-mail'},
        }
        for dependency, expected in allowed.items():
            with self.subTest(dependency=dependency):
                self.assertEqual({p for p, deps in self.deps.items() if dependency in deps}, expected)

    def test_client_is_self_contained(self):
        root = release.ROOT
        for package in self.packages.values():
            for dep in package['dependencies']:
                if dep.get('path'):
                    self.assertTrue(Path(dep['path']).resolve().is_relative_to(root), dep['name'])
        self.assertEqual(self.deps['owl'] & self.packages.keys(),
                         {'owl-desktop', 'owl-license', 'owl-rig'})
        self.assertEqual(self.deps['owl-desktop'] & self.packages.keys(),
                         {'owl-app', 'owl-license', 'owl-ui', 'owl-platform'})
        for source in release.OFFICIAL.sources().values():
            self.assertTrue(source.resolve().is_relative_to(root))
            self.assertNotIn('private', source.relative_to(root).parts)

    def test_build_cannot_publish_or_load_official_secrets(self):
        workflow = (release.ROOT / '.github/workflows/build.yml').read_text(encoding='utf-8')
        for forbidden in ('contents: write', 'gh release', 'refs/tags/', 'secrets.', 'tags:'):
            self.assertNotIn(forbidden, workflow)
        self.assertIn('Owl-v', workflow)
        self.assertEqual(release.OFFICIAL.identifier, 'com.owl.desktop')
        self.assertEqual(release.OFFICIAL.data_env, 'OWL_DATA_DIR')

    def test_mail_and_manual_tasks_do_not_require_ai(self):
        for root in ['owl-core', 'owl-mail', 'owl-tasks', 'owl-security']:
            deps = self.deps[root] & self.packages.keys()
            self.assertTrue(deps <= {'owl-core'}, (root, deps))
        self.assertEqual(self.deps['owl-oauth'] & self.packages.keys(), {'owl-security', 'owl-core'})
        self.assertEqual(self.deps['owl-ui'] & self.packages.keys(), {'owl-app'})
        self.assertFalse(self.deps['owl-license'])

    def test_tools_skills_and_workflows_have_no_send_or_provider_adapter(self):
        self.assertEqual(self.deps['owl-tools'] & self.packages.keys(), {'owl-core', 'owl-tasks'})
        for name in ['owl-tools', 'owl-skills', 'owl-workflow']:
            pending = [name]
            seen = set()
            while pending:
                dep = pending.pop()
                seen.add(dep)
                pending.extend((self.deps[dep] & self.packages.keys()) - seen)
            self.assertFalse(seen & {'owl-mail', 'owl-security', 'owl-rig', 'owl-ui'}, name)

    def test_workspace_licenses_and_version(self):
        hashes = licenses.fingerprints(release.ROOT)
        text = (release.ROOT / licenses.OUTPUT).read_text(encoding='utf-8')
        version = release.project_version()
        for name, package in self.packages.items():
            with self.subTest(package=name):
                self.assertEqual(package['version'], version)
                self.assertEqual(package['publish'], [])
                self.assertNotIn(f'\n{name} {version} |', text)
                if name != 'owl':
                    self.assertIn(f'crates/{name}/Cargo.toml', hashes)
