"""检查工作区自包含性与本机依赖许可。

@author Andersen
"""
import hashlib
from pathlib import Path, PurePosixPath
import struct

import licenses
from project import host, metadata, options, read, run
from release import ROOT, project_version


# 根目录和文档目录只发布经过审核的使用说明、接口约定和授权材料。
PUBLIC_DOCS = {
    'CLA.md', 'COMMERCIAL.md', 'CONTRIBUTING.md', 'DISTRIBUTION.md', 'README.md',
    'THIRD_PARTY_SOURCES.md', 'TRADEMARK.md', 'docs/ai-permissions.md', 'docs/ai-results.md',
    'docs/readme/en.md', 'docs/readme/zh-Hant.md', 'docs/readme/ja.md', 'docs/readme/ko.md',
    'docs/architecture.md', 'docs/commercial-release.md', 'docs/credentials.md',
    'docs/design-system.md', 'docs/desktop-modules.md', 'docs/distribution.md', 'docs/mail-rendering.md',
    'docs/oauth.md', 'docs/security-center.md', 'docs/size-budget.md', 'docs/user-guide.md',
}
# 首页仅使用逐张审核的模拟邮件截图，其他设计稿和截图仍然拒绝。
PUBLIC_SCREENSHOTS = {
    'docs/screenshots/v2/inbox.png', 'docs/screenshots/v2/compose.png', 'docs/screenshots/v2/tasks.png',
    'docs/screenshots/v2/assistant.png', 'docs/screenshots/v2/matrix.png', 'docs/screenshots/v2/reports.png',
    'docs/screenshots/v2/automation.png', 'docs/screenshots/v2/security.png', 'docs/screenshots/v2/appearance.png',
}
# 构建时需要的图像、资源定义及随附授权文本以外的设计资料独立保管。
ASSET_TYPES = {'.png', '.svg', '.icns', '.ico', '.rs', '.rc'}
# 真实邮件、数据库、凭据、证书及历史归档不得进入源码。
PRIVATE_SUFFIXES = ('.key', '.p12', '.pfx', '.pem', '.cer', '.crt', '.mobileprovision',
                    '.db', '.sqlite', '.sqlite3', '.eml', '.mbox', '.msg', '.pst', '.ost',
                    '.bundle', '.zip', '.local', '.log')


# 已核验的图标附加块只记录 sRGB 色彩空间以及 1024 像素的宽高。
ICON_DIMENSIONS_SHA256 = 'f62cf4bad7b5386bf5954932f63a11503c57b99d25c362334dddced45ce30b2d'


def check_path(name, mode):
    """按 Git 索引的路径和文件模式检查，避免读取工作区外的链接目标。"""
    path = PurePosixPath(name)
    parts = tuple(part.lower() for part in path.parts)
    document = parts[0] == 'docs' or (len(parts) == 1 and path.suffix.lower() in {'.md', '.txt'})
    asset = parts[0] == 'assets' and name not in {
        'assets/providers/LICENSE', 'assets/windows/app.manifest',
    }
    if (mode not in ('100644', '100755')
            or any(part in {'private', 'internal', 'target', '.idea', '.vscode', '.env'}
                   or part.startswith('.env.') for part in parts)
            or parts[-1] in {'storage.json', 'bootstrap.json', 'credentials.json', '.ds_store'}
            or parts[-1].endswith(PRIVATE_SUFFIXES)
            or any(x in parts[-1] for x in ('.db-', '.sqlite-', '.sqlite3-'))
            or (document and name not in PUBLIC_DOCS and name not in PUBLIC_SCREENSHOTS
                and name != 'THIRD_PARTY_LICENSES.txt')
            or (asset and path.suffix.lower() not in ASSET_TYPES)):
        raise ValueError(f'未通过公开文件检查 {name}')


def check_public_files():
    """检出目录核对所有暂存路径。源码包无需 Git，也须验证原图仅含图像和色彩信息。"""
    if (ROOT / '.git').exists():
        for row in read('git', 'ls-files', '--stage', '-z').split('\0'):
            if row:
                info, name = row.split('\t', 1)
                check_path(name, info.split()[0])
    check_icon((ROOT / 'assets/owl-icon.png').read_bytes())


def check_icon(data):
    """按块检查图标源文件，在读取像素前拒绝未审核的附加信息和截断文件。"""
    if not data.startswith(b'\x89PNG\r\n\x1a\n'):
        raise ValueError('图标必须使用 PNG')
    offset = 8
    pixels = False
    while offset + 12 <= len(data):
        size, tag = struct.unpack_from('>I4s', data, offset)
        if (offset == 8) != (tag == b'IHDR') or offset + size + 12 > len(data):
            raise ValueError('图标块位置或长度异常')
        if tag not in {b'IHDR', b'IDAT', b'IEND', b'sRGB', b'gAMA', b'cHRM', b'eXIf', b'PLTE', b'tRNS'}:
            raise ValueError('图标包含未审核的附加信息')
        if (tag == b'eXIf' and
                hashlib.sha256(data[offset + 8:offset + 8 + size]).hexdigest() != ICON_DIMENSIONS_SHA256):
            raise ValueError('图标附加信息与审核记录不符')
        offset += size + 12
        if tag == b'IDAT' and size:
            pixels = True
        if tag == b'IEND':
            if not pixels or size or offset != len(data):
                raise ValueError('图标缺少像素或含有尾随内容')
            return
    raise ValueError('图标数据不完整或含有尾随内容')


def check():
    """源码归档无需 Git。检出目录另行核对暂存文件及敏感路径。"""
    if (ROOT / '.git').exists():
        run('git', 'diff', '--check')
        run('git', 'diff', '--cached', '--check')
    check_public_files()
    for package in metadata()['packages']:
        for dep in package['dependencies']:
            if dep.get('path') and not Path(dep['path']).resolve().is_relative_to(ROOT):
                raise ValueError(f"外部路径依赖 {dep['name']}")
    licenses.verify()
    licenses.verify_tree(host()[0])
    print('Owl', project_version(), '依赖和许可检查通过', flush=True)


if __name__ == '__main__':
    options(__doc__)
    check()
