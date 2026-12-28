"""从两个发布目标生成可离线分发的第三方清单。只读取 Cargo 锁定的本地源码。

@author Andersen
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

# 相对脚本定位的仓库根目录。
ROOT = Path(__file__).resolve().parent.parent
# 许可清单展示名与受支持目标三元组的映射。
TARGETS = {'macOS': 'aarch64-apple-darwin', 'Windows': 'x86_64-pc-windows-msvc'}
# 面向使用者的第三方许可合集。
OUTPUT = 'THIRD_PARTY_LICENSES.txt'
# 保存许可校验指纹的版本控制文件。
MANIFEST = 'third-party/manifest.json'
# 随发行包交付的对应源码目录。
SOURCE = 'third-party/option-ext-0.2.0/'
# 对应源码中经过核对的文件清单。
SOURCE_FILES = ('Cargo.toml', 'Cargo.toml.orig', 'LICENSE.txt', 'README.md', 'src/lib.rs', 'src/impl.rs')
# 图标库的独立授权声明。
LUCIDE = 'third-party/LICENSE-LUCIDE'
# 缺少独立文本时可引用的标准许可原文。
APACHE = 'third-party/LICENSE-APACHE-2.0'
# 安装包必须同时附带的两份可选许可原文。
TERMS = ('licenses/PolyForm-Noncommercial-1.0.0.txt', 'licenses/PolyForm-Internal-Use-1.0.0.txt')
# 修改后必须重新核对许可的构建输入。
INPUTS = ('frontend/package.json', 'frontend/package-lock.json', 'third-party/upstream/webview2-MIT.txt',
          'third-party/upstream/alloc-stdlib-BSD.txt', 'LICENSE', 'NOTICE', 'COMMERCIAL.md', 'TRADEMARK.md', *TERMS, 'Cargo.toml', 'Cargo.lock', 'scripts/licenses.py', APACHE,
          'third-party/upstream/objc2-MIT.txt', 'third-party/upstream/objc2-LICENSE.md',
          'third-party/upstream/taffy-MIT.txt', 'third-party/upstream/seahash-MIT.txt')
# 校验和发布共用的生成文件清单。
GENERATED = (OUTPUT, LUCIDE, *(SOURCE + path for path in SOURCE_FILES))
# 只接受已复核的表达式。AND 的附加条款必须有原文，MPL 包需要单独决定源码提供方式。
REVIEWED = {
    'MIT', 'Apache-2.0', 'BSL-1.0', 'Zlib', 'BSD-2-Clause', 'BSD-3-Clause', '0BSD', 'CC0-1.0',
    'Unicode-3.0', 'MIT OR Apache-2.0', 'Apache-2.0 OR MIT', 'Unlicense OR MIT',
    'MIT OR Apache-2.0 OR Zlib', 'Zlib OR Apache-2.0 OR MIT', 'MIT OR Zlib OR Apache-2.0',
    '0BSD OR MIT OR Apache-2.0', 'Apache-2.0 OR BSL-1.0', 'BSD-3-Clause OR Apache-2.0',
    'BSD-2-Clause OR Apache-2.0 OR MIT', 'BSD-2-Clause OR MIT OR Apache-2.0',
    'Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT', 'CC0-1.0 OR MIT-0 OR Apache-2.0',
    '(Apache-2.0 OR MIT) AND BSD-3-Clause', '(MIT OR Apache-2.0) AND Unicode-3.0',
}
# 需要额外核查对应源码交付方式的包和版本。
MPL = {('cssparser', '0.38.0'), ('cssparser-macros', '0.7.1'), ('dtoa-short', '0.3.5'), ('selectors', '0.41.0'),
       ('option-ext', '0.2.0'), ('cbindgen', '0.28.0')}


def validate_license(key, expression):
    """只允许已审阅的授权表达式和明确列出的组合例外。"""
    normalized = re.sub(r'\s*/\s*', ' OR ', expression or '')
    if (key, normalized) in {(('brotli', '9.1.6'), 'BSD-3-Clause AND MIT'),
                            (('brotli-decompressor', '6.4.2'), 'BSD-3-Clause OR MIT')}:
        return
    if key == ('dpi', '0.1.2') and normalized == 'Apache-2.0 AND MIT':
        return
    if normalized not in REVIEWED and not (normalized == 'MPL-2.0' and key in MPL):
        raise ValueError(f'待审核许可 {key} {expression}')


def cargo(*args):
    """通过离线锁定的依赖图获取元数据，不更新工作区锁文件。"""
    return subprocess.check_output(['cargo', *args, '--locked', '--offline'], cwd=ROOT,
                                   encoding='utf-8')


def check_native_ui(name):
    # 检查目标平台的实际依赖，锁文件可能列出未启用的可选后端。
    """检查实际启用的桌面后端，拒绝引入未审核的浏览器依赖。"""
    if name.startswith(('gpui-fast', 'cef-sys', 'chromiumoxide')) or name == 'webkit2gtk':
        raise ValueError(f'当前双平台仅使用 Tauri 系统 WebView，请复核依赖 {name}')


def native_tool_dependencies(metadata, active):
    """补齐目标系统原生构建时才启用的工具依赖，避免交叉解析沿用本机配置。"""
    # Cargo 的目标过滤元数据已筛选平台，构建工具在 cargo tree 中却按当前宿主编译。
    nodes = {node['id']: node['deps'] for node in metadata['resolve']['nodes']}
    tools = {dep['pkg'] for root in metadata['workspace_members'] for dep in nodes[root]
             if dep['pkg'] in active and any(k['kind'] == 'build' for k in dep['dep_kinds'])}
    pending = [dep['pkg'] for tool in tools for dep in nodes[tool]
               if any(k['target'] and k['kind'] in (None, 'build') for k in dep['dep_kinds'])]
    # 已命中的节点沿用真实构建树，避免重复扩展元数据中合并的可选特性。
    extra = set()
    while pending:
        package = pending.pop()
        if package in active or package in extra:
            continue
        extra.add(package)
        pending.extend(dep['pkg'] for dep in nodes[package]
                       if any(k['kind'] in (None, 'build') for k in dep['dep_kinds']))
    return extra


def packages():
    """合并两个目标和宿主工具实际使用的第三方包版本。"""
    selected = {}
    # 构建脚本按宿主平台选择依赖，交叉构建时必须同时解析宿主元数据。
    host = subprocess.check_output(['rustc', '-vV'], text=True).split('host: ')[1].splitlines()[0]
    host_metadata = json.loads(cargo('metadata', '--format-version', '1', '--filter-platform', host))
    for platform, target in TARGETS.items():
        tree = cargo('tree', '--workspace', '--target', target, '-e', 'normal,build', '--prefix', 'none',
                     '--format', '{p}')
        metadata = json.loads(cargo('metadata', '--format-version', '1', '--filter-platform', target))
        by_version = {}
        for item in metadata['packages']:
            key = (item['name'], item['version'])
            if key in by_version:
                raise ValueError(f'依赖来源重复，需要人工审核 {key}')
            by_version[key] = item
        for item in host_metadata['packages']:
            by_version.setdefault((item['name'], item['version']), item)
        active = set()
        for row in filter(str.strip, tree.splitlines()):
            name, version = row.split()[:2]
            check_native_ui(name)
            key = (name, version.removeprefix('v'))
            item = by_version[key]
            active.add(item['id'])
        active.update(native_tool_dependencies(metadata, active))
        for key, item in by_version.items():
            if item['id'] not in active or item['id'] in metadata['workspace_members']:
                continue
            check_native_ui(item['name'])
            validate_license(key, item['license'])
            selected.setdefault(key, (item, set()))[1].add(platform)
    return selected


def documents(key, item, selected):
    """优先使用包内原文，仅对核实过的上游来源采用替代文本。"""
    root = Path(item['manifest_path']).parent
    files = [f for f in sorted(root.iterdir()) if f.is_file() and
             re.match(r'^(COPYING|LICENSE|LICENCE|COPYRIGHT|NOTICE|UNLICENSE)', f.name, re.I)]
    if files:
        return files
    name, version = key
    # 部分工作区成员发布到 crates.io 时只在同一提交的根包内提供许可。
    for parent in [('rig', '0.47.2'), ('pulp', '0.22.3'), ('rust-i18n', '4.2.4')]:
        if parent not in selected:
            continue
        parent_item = selected[parent][0]
        if item['repository'] and item['repository'] == parent_item['repository']:
            other = Path(parent_item['manifest_path']).parent
            def commit(directory):
                """对比发布包记录的源码提交，防止跨版本借用许可。"""
                return json.loads((directory / '.cargo_vcs_info.json').read_text())['git']['sha1']
            if commit(root) == commit(other) and (other / 'LICENSE').is_file():
                return [other / 'LICENSE']
    if 'Apache-2.0' in item['license'] and ' AND ' not in item['license']:
        return [ROOT / APACHE]
    if item['repository'] == 'https://github.com/madsmtm/objc2':
        return [ROOT / 'third-party/upstream/objc2-MIT.txt', ROOT / 'third-party/upstream/objc2-LICENSE.md']
    if key == ('alloc-stdlib', '0.3.0'):
        return [ROOT / 'third-party/upstream/alloc-stdlib-BSD.txt']
    if key == ('selectors', '0.41.0'):
        return [Path(selected[('cssparser', '0.38.0')][0]['manifest_path']).parent / 'LICENSE']
    if item['repository'] == 'https://github.com/wravery/webview2-rs':
        return [ROOT / 'third-party/upstream/webview2-MIT.txt']
    if key == ('taffy', '0.16.1'):
        return [ROOT / 'third-party/upstream/taffy-MIT.txt']
    if key == ('seahash', '4.1.0'):
        # 该发布包仅提供 MIT 声明和作者名，附标准 MIT 正文并保留 Cargo 中的作者。
        return [ROOT / 'third-party/upstream/seahash-MIT.txt']
    raise ValueError(f'缺少许可原文 {name} {version}')


def generate():
    """汇总依赖、去重声明并复制需分发的原文和源码。"""
    selected = packages()
    texts = {}
    lines = ['Owl | Third-party licenses and attributions',
             'macOS arm64 / Windows x64, including build-time dependencies.',
             'Original terms apply to each component. See NOTICE and THIRD_PARTY_SOURCES.md.',
             'The bracketed numbers refer to shared license texts below.', '']
    for key, (item, platforms) in sorted(selected.items()):
        files = documents(key, item, selected)
        if ' AND ' in item['license'] and not any(
                f.name in ('LICENSE-UNICODE', 'LICENSE-WHATWG', 'LICENSE-LIBM-MIT', 'LICENSE.MIT') for f in files):
            raise ValueError(f'缺少附加条款 {key}')
        if key == ('brotli', '9.1.6') and not {'LICENSE.MIT', 'LICENSE.BSD-3-Clause'} <= {f.name for f in files}:
            raise ValueError('缺少 brotli 许可文件')
        ids = []
        for path in files:
            text = path.read_text(encoding='utf-8-sig').strip()
            if not text:
                raise ValueError(f'空白许可文件 {path}')
            ids.append(str(texts.setdefault(text, len(texts) + 1)))
        name, version = key
        lines.append(f'{name} {version} | {", ".join(sorted(platforms))} | {item["license"]} | [{", ".join(ids)}]')
        lines.append(f'  https://crates.io/crates/{name}/{version}')
        if item['authors']:
            lines.append('  ' + ', '.join(item['authors']))
    # Vue 与运行时依赖按锁文件逐项核对版本和随包许可。
    lock = json.loads((ROOT / 'frontend/package-lock.json').read_text(encoding='utf-8'))
    count = 0
    for path, info in sorted(lock['packages'].items()):
        if not path or info.get('dev'):
            continue
        root = (ROOT / 'frontend' / path).resolve()
        if not root.is_relative_to(ROOT / 'frontend/node_modules'):
            raise ValueError('前端依赖必须位于 node_modules')
        package = json.loads((root / 'package.json').read_text(encoding='utf-8'))
        expression = info['license']
        if package['version'] != info['version'] or expression not in {
                'MIT', 'ISC', 'Apache-2.0 OR MIT', '(MPL-2.0 OR Apache-2.0)', 'BSD-2-Clause', 'BSD-3-Clause', 'Apache-2.0'}:
            raise ValueError(f'请审核前端依赖 {path}')
        ids = []
        for file in sorted(root.glob('LICENSE*')):
            text = file.read_text(encoding='utf-8-sig').strip()
            if not text:
                raise ValueError(f'前端许可为空 {path}')
            ids.append(str(texts.setdefault(text, len(texts) + 1)))
        if not ids:
            raise ValueError(f'缺少前端许可 {path}')
        name, version = package['name'], package['version']
        count += 1
        lines.append(f'npm {name} {version} | macOS, Windows | {expression} | [{", ".join(ids)}]')
        lines.append(f'  https://www.npmjs.com/package/{name}/v/{version}')
    for text, number in texts.items():
        lines.extend(['', f'===== [{number}] =====', '\n'.join(line.rstrip() for line in text.split('\n'))])
    outputs = {OUTPUT: ('\n'.join(lines) + '\n').encode()}
    def directory(key):
        """从已选中的精确版本定位本机依赖源目录。"""
        return Path(selected[key][0]['manifest_path']).parent
    outputs[LUCIDE] = (directory(('gpui-kit-assets', '1.1.0')) / 'LICENSE-LUCIDE').read_bytes()
    for path in SOURCE_FILES:
        outputs[SOURCE + path] = (directory(('option-ext', '0.2.0')) / path).read_bytes()
    for name, data in outputs.items():
        path = ROOT / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    manifest = {'packages': len(selected), 'frontend': count, 'files': fingerprints(ROOT)}
    (ROOT / MANIFEST).write_text(json.dumps(manifest, indent=2, sort_keys=True) + '\n', encoding='utf-8')
    print(f'已生成 {len(selected)} 项依赖声明，{len(texts)} 份去重文本')


def fingerprints(root):
    """统一换行后记录输入与生成文件摘要，拒绝空文件。"""
    hashes = {}
    manifests = sorted(p.relative_to(root).as_posix() for p in (root / 'crates').glob('*/Cargo.toml'))
    for path in (*INPUTS, *manifests, *GENERATED):
        data = (root / path).read_bytes().replace(b'\r\n', b'\n')
        if not data.strip():
            raise ValueError(f'文件为空 {path}')
        hashes[path] = hashlib.sha256(data).hexdigest()
    return hashes


def verify(root=ROOT):
    """校验构建输入与随包文件是否仍符合审核清单。"""
    manifest = json.loads((root / MANIFEST).read_text(encoding='utf-8'))
    if manifest['files'] != fingerprints(root):
        raise ValueError('依赖或第三方许可文件已变更。请复核后执行 python3 scripts/licenses.py --generate')
    return GENERATED


def verify_tree(target):
    """与实际构建主机的依赖图核对，避免跨平台解析漏掉宿主工具。"""
    platform = next(name for name, triple in TARGETS.items() if triple == target)
    listed = set()
    for row in (ROOT / OUTPUT).read_text(encoding='utf-8').split('===== [1]')[0].splitlines():
        parts = row.split(' | ')
        if len(parts) == 4 and platform in parts[1].split(', '):
            listed.add(parts[0])
    tree = cargo('tree', '--workspace', '--target', target, '-e', 'normal,build', '--prefix', 'none',
                 '--format', '{p}')
    metadata = json.loads(cargo('metadata', '--no-deps', '--format-version', '1'))
    local = {(p['name'], 'v' + p['version']) for p in metadata['packages']
             if p['id'] in metadata['workspace_members']}
    actual = set()
    for row in filter(str.strip, tree.splitlines()):
        name, version = row.split()[:2]
        check_native_ui(name)
        if (name, version) not in local:
            actual.add(f'{name} {version.removeprefix("v")}')
    if actual - listed:
        raise ValueError(f'清单缺少 {platform} 依赖 {sorted(actual - listed)}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--generate', action='store_true')
    parser.add_argument('--target', choices=TARGETS.values())
    args = parser.parse_args()
    if args.generate:
        generate()
    verify()
    if args.target:
        verify_tree(args.target)
