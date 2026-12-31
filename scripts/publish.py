"""默认离线验收。只有受保护的版本标签任务可发布，永不运行归档内的程序。

@author Andersen
"""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
from urllib.error import HTTPError
from urllib.request import build_opener, HTTPRedirectHandler, Request
import zipfile

# 相对脚本定位的仓库根目录。
ROOT = Path(__file__).resolve().parents[1]
# 唯一允许接收正式版本的公开仓库。
PUBLIC = 'syngtu-com/owl'
# 随两个平台归档一同上传的摘要文件。
SUMS = 'SHA256SUMS.txt'


def require(condition, message):
    """校验失败时保留现有草稿和文件，终止后续发布动作。"""
    if not condition:
        raise ValueError(message)


def metadata(tag, pin):
    """仅接受规范版本和完整提交号，拒绝可移动的分支引用。"""
    require(re.fullmatch(r'v[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?', tag)
            and re.fullmatch('[0-9a-f]{40}', pin), '版本或源码提交无效')
    return tag, pin


# 对外交付说明经审核后的摘要，防止交付说明未经复核发生变化。
README_SHA = 'e500679ec92b90c0b1966c401f70fa652e23e3779e5f32db848d678e91e5137f'
# 两种平台及应用资源目录都必须包含的许可文件。
DOCUMENTS = (
    'LICENSE', 'COMMERCIAL.md', 'NOTICE', 'TRADEMARK.md', 'THIRD_PARTY_SOURCES.md',
    'licenses/PolyForm-Internal-Use-1.0.0.txt', 'licenses/PolyForm-Noncommercial-1.0.0.txt',
    'THIRD_PARTY_LICENSES.txt', 'third-party/LICENSE-APACHE-2.0', 'third-party/LICENSE-LUCIDE',
    'assets/providers/LICENSE', 'vendor/gpui_platform_macos/LICENSE-APACHE',
    'vendor/gpui_platform_macos/PATCHES.md', 'vendor/core-text/COPYRIGHT',
    'vendor/core-text/LICENSE-APACHE', 'vendor/core-text/LICENSE-MIT', 'vendor/core-text/PATCHES.md',
    *('third-party/option-ext-0.2.0/' + name for name in
      ('Cargo.toml', 'Cargo.toml.orig', 'LICENSE.txt', 'README.md', 'src/lib.rs', 'src/impl.rs')),
)
# 其余同系列运行库可选，以下三个是启动 Windows 客户端的最低要求。
RUNTIME = {'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'}


def check_zip(path, pin, mac):
    """检查归档路径、允许的交付材料以及对应的公开提交。"""
    prefix = path.stem + '/'
    resources = 'Owl.app/Contents/Resources/'
    program = 'Owl.app/Contents/MacOS/owl' if mac else 'Owl.exe'
    required = {program, 'source.rev', 'README.md', 'assets/owl.png', *DOCUMENTS}
    if mac:
        required.update(resources + doc for doc in DOCUMENTS)
        required.update(('Owl.app/Contents/Info.plist', 'Owl.app/Contents/_CodeSignature/CodeResources'))
    found = set()
    with zipfile.ZipFile(path) as archive:
        names = set()
        for info in archive.infolist():
            name = info.filename
            parts = PurePosixPath(name).parts
            require(name.casefold() not in names and '\\' not in name and '..' not in parts
                    and not stat.S_ISLNK(info.external_attr >> 16), '归档路径异常')
            names.add(name.casefold())
            require(name.rstrip('/') == '/'.join(parts) and ':' not in name, '归档路径异常')
            require(name.startswith(prefix), '归档目录与版本不符')
            if info.is_dir():
                continue
            item = name[len(prefix):]
            if mac:
                extra = re.fullmatch(r'Owl\.app/Contents/Resources/Owl-[0-9a-f]{12}\.icns', item)
            else:
                extra = re.fullmatch(r'(msvcp|vcruntime|concrt|vccorlib|vcomp)[0-9a-z_]+\.dll', item, re.I)
            require(item in required or extra, '归档中含有未审核文件')
            require(info.file_size > 0, '归档中含有空文件')
            found.add(item)
        require(required <= found, '缺少发布程序、资源或许可文件')
        if mac:
            require(sum(item.endswith('.icns') for item in found) == 1, '应用图标数量错误')
            for doc in DOCUMENTS:
                require(archive.read(prefix + doc) == archive.read(prefix + resources + doc), '应用内外声明不一致')
        else:
            require(RUNTIME <= {item.lower() for item in found}, '缺少 Windows 运行库')
        # 对照当前发布提交，防止内容被替换后随新的校验清单一起通过。
        for doc in DOCUMENTS:
            expected = (ROOT / doc).read_bytes().replace(b'\r\n', b'\n')
            actual = archive.read(prefix + doc).replace(b'\r\n', b'\n')
            require(actual == expected, f'随包材料与源码不符：{doc}')
        require(archive.read(prefix + 'assets/owl.png') == (ROOT / 'assets/owl.png').read_bytes(),
                '随包图标与源码不符')
        text = archive.read(prefix + 'README.md').replace(b'\r\n', b'\n')
        require(hashlib.sha256(text).hexdigest() == README_SHA, '交付说明不匹配')
        require(archive.read(prefix + 'source.rev').strip() == pin.encode(), '公开源码版本不匹配')


def assets(root, tag, pin):
    """独立按文件名、文件类型、内容白名单和两套摘要复核发行目录。"""
    dist = root / 'target/dist'
    files = [dist / f'Owl-{tag}-{target}' for target in (
        'macos-arm64.zip', 'windows-x64.zip', 'macos-arm64.dmg', 'windows-x64-setup.exe')]
    sums = [path.with_name(path.name + '.sha256') for path in files]
    checksum = dist / SUMS
    payload = files + sums + [checksum]
    require(set(dist.iterdir()) == set(payload), '发布目录必须仅含四个包和五个校验文件')
    require(all(p.is_file() and not p.is_symlink() for p in payload), '非法文件')
    lines = []
    for path in sorted(files):
        require(0 < path.stat().st_size <= 192 * 1024 * 1024, '安装包大小异常')
        data = path.read_bytes()
        if path.suffix == '.zip':
            check_zip(path, pin, path == files[0])
        elif path.suffix == '.dmg':
            require(data[-512:-508] == b'koly', 'DMG 格式异常')
        else:
            offset = int.from_bytes(data[60:64], 'little')
            require(data.startswith(b'MZ') and data[offset:offset+4] == b'PE\0\0', 'EXE 格式异常')
        line = f'{hashlib.sha256(data).hexdigest()}  {path.name}\n'.encode('ascii')
        require(path.with_name(path.name + '.sha256').read_bytes() == line, '单项 SHA-256 不一致')
        lines.append(line)
    require(checksum.read_bytes() == b''.join(lines), 'SHA-256 不一致')
    return payload


class NoRedirect(HTTPRedirectHandler):
    """禁止携带发布授权的请求跟随重定向。"""
    def redirect_request(self, *args):
        """拒绝为新地址构造带有原请求头的请求。"""
        return None


def github_error(exc):
    """只报告可识别的错误类别及请求编号，不回显令牌、请求头或服务端原文。"""
    try:
        data = json.loads(exc.read(8192))
    except (ValueError, OSError):
        data = {}
    message = str(data.get('message', '')).lower() if isinstance(data, dict) else ''
    headers = exc.headers or {}
    details = []
    if exc.code == 429 or (exc.code == 403 and
                           ('rate limit' in message or headers.get('X-RateLimit-Remaining') == '0')):
        details.append('GitHub API 限流，请等待额度恢复后重试')
    elif exc.code == 401:
        details.append('令牌无效或已过期')
    elif exc.code == 403:
        if 'resource not accessible by integration' in message:
            details.append('Resource not accessible by integration')
        elif 'resource not accessible by personal access token' in message:
            details.append('个人令牌无权访问该资源')
        elif 'ruleset' in message or 'protected tag' in message:
            details.append('仓库规则或标签保护拒绝操作')
        details.append('请核对作业实际权限、仓库策略和标签状态')
    elif exc.code == 422:
        details.append('请求校验失败，请核对标签、同名草稿和附件')
    permissions = headers.get('X-Accepted-GitHub-Permissions', '')
    if re.search(r'\bworkflows=write\b', permissions):
        details.append('接口列出了 workflows=write，请检查是否额外指定了工作流不同的提交')
    request_id = headers.get('X-GitHub-Request-Id', '')
    if re.fullmatch(r'[A-Fa-f0-9:]{4,100}', request_id):
        details.append('GitHub 请求编号 ' + request_id)
    return ' · '.join(details)


def github(method, path, payload=None):
    """只访问指定的公开仓库，查询不存在的标签或发行版时返回空值。"""
    upload = isinstance(payload, Path)
    host = 'uploads.github.com' if upload else 'api.github.com'
    headers = {'Authorization': 'Bearer ' + os.environ['GITHUB_TOKEN'],
               'Accept': 'application/vnd.github+json', 'User-Agent': 'Owl-release'}
    data = None
    if upload:
        data = payload.read_bytes()
        headers['Content-Type'] = {'.zip': 'application/zip', '.dmg': 'application/x-apple-diskimage',
                                   '.exe': 'application/octet-stream'}.get(payload.suffix, 'text/plain')
    elif payload is not None:
        data = json.dumps(payload).encode()
        headers['Content-Type'] = 'application/json'
    url = f'https://{host}/repos/{PUBLIC}{path}'
    request = Request(url, data=data, headers=headers, method=method)
    try:
        with build_opener(NoRedirect).open(request, timeout=180) as response:
            return json.load(response)
    except HTTPError as exc:
        if method == 'GET' and exc.code == 404 and path.startswith(('/git/ref/tags/', '/releases/tags/')):
            return None
        detail = github_error(exc)
        endpoint = path.split('?', 1)[0]
        raise RuntimeError(f'GitHub {method} {endpoint} HTTP {exc.code} {detail}'.rstrip()) from None


def check_event(event, tag, pin):
    """只接受官方仓库新建的轻量标签，拒绝重打标签或替换源码提交。"""
    repo = event['repository']
    require(repo['full_name'] == PUBLIC and repo['private'] is False and
            event['ref'] == 'refs/tags/' + tag and event['deleted'] is False and
            event['created'] is True and event['after'] == pin and not event.get('forced'),
            '只允许在官方仓库新建与构建提交一致的版本标签')


def check_tag(api, tag, pin):
    """校验现有轻量标签，禁止发布任务自行创建或移动标签。"""
    ref = api('GET', '/git/ref/tags/' + tag)
    obj = (ref or {}).get('object', {})
    require(obj.get('type') == 'commit' and obj.get('sha') == pin, '发布标签缺失或已变化')


def check_conflicts(api, tag):
    """逐页核对可见的草稿，避免按标签查询遗漏尚未公开的版本。"""
    require(api('GET', '/releases/tags/' + tag) is None, '同名版本已存在，禁止覆盖')
    page = 1
    while True:
        releases = api('GET', f'/releases?per_page=100&page={page}')
        require(all(item['tag_name'] != tag for item in releases), '存在同名草稿，请人工核对')
        if len(releases) < 100:
            return
        page += 1


# 以标签绑定本次变更，后续版本不会沿用上一版说明。
RELEASE_NOTES = {
    'v2.0.7': (
        '## 邮箱联动与同步提醒\n\n'
        '- 修复同步后可能无法打开或保存「操作联动」的问题。修改联动设置会保留同步详情和跳过邮件列表。其他邮箱收信时，也可以为当前邮箱选择同步文件夹或处理写回任务。\n'
        '- 服务商接受已读或星标操作但未返回完整回执时，Owl 会再查询一次该邮件的状态。仍无法确认的任务会保留在「设置 → 权限管理 → 执行记录」，请在服务商处核对后选择「已核对，结束写回」。\n'
        '- 单封超过 16 MiB 或本轮 64 MiB 额度不足时，仍可查看跳过原因，单独达到限额不会触发同步警告。取消全部附加文件夹后，会清除相应的旧提醒。\n'
        '- 修复网络较慢时跳过邮件列表可能一直加载、旧设置覆盖新选择的问题。展开的服务器文件夹列表会随目录变化刷新，加载失败可重新加载。\n\n'
        '## 升级提示\n\n'
        '升级前请保存草稿，等待同步完成，并[备份数据目录](https://github.com/syngtu-com/owl/blob/v2.0.7/docs/user-guide.md#数据目录与备份)。'
        '从托盘或菜单栏退出 Owl 后，macOS 用户请打开 DMG 并替换「应用程序」中的 Owl，Windows x64 用户请使用原账户覆盖安装。'
        '升级会沿用现有邮箱、联动设置和数据目录。此前结果不确定的写回任务仍需核对，Owl 不会自动重新提交。\n\n'
    ),
    'v2.0.6': (
        '## 服务器垃圾邮件与多文件夹同步\n\n'
        '- 修复 Outlook 等服务商直接投到垃圾邮件文件夹的新信可能漏收的问题。点邮箱旁的刷新按钮，再打开「垃圾箱」查看。垃圾箱单独显示未读数，打开邮件会保留未读状态。\n'
        '- 在「邮箱管理 → 同步详情 → 服务器文件夹」查看最近一次完整检查的下载、跳过和异常情况。可以为每个邮箱单独开启归档、已删除和最多 8 个自定义文件夹的只读同步。自定义文件夹中的邮件显示在归档里，取消选择会保留本地邮件。\n'
        '- 实时监听仍只检查收件箱。正常智能模式约每 5 分钟完整检查一次，每个目录检查最近 50 封。每轮共用 64 MiB 下载额度，超过 16 MiB 的邮件单独跳过，可手动补收不超过 32 MiB 的原信。\n'
        '- 服务器垃圾邮件不触发普通新信通知和收件自动化。只读同步的邮件在本机操作，不写回服务器。跨文件夹移动时重新核对位置和权限，证据不足时保留独立副本。\n'
        '- 新的同步提示和阅读保护说明均提供简体中文与英文。在「设置 → 外观 → 界面语言」切换语言，手动翻译可另选目标语言。切换界面不会改写原信、草稿或已有译文。\n\n'
        '## 升级提示\n\n'
        '升级前请保存草稿，等待同步完成，并[备份数据目录](https://github.com/syngtu-com/owl/blob/v2.0.6/docs/user-guide.md#数据目录与备份)。'
        '手动升级前请从托盘或菜单栏退出 Owl。macOS 打开 DMG 并替换「应用程序」中的 Owl，Windows x64 使用原账户覆盖安装。'
        '首次启动会升级本地数据库，沿用原有数据目录和自定义路径。旧版无法直接打开升级后的数据库，如需回退，请使用升级前的备份。\n\n'
    ),
    'v2.0.5': (
        '## 中英文界面与更新提示\n\n'
        '- 在「设置 → 外观 → 语言」选择简体中文或 English。主窗口、独立助手、托盘菜单和未读提示随语言切换。Windows 安装向导可单独选择语言。\n'
        '- 界面语言和邮件翻译目标语言可分别设置。切换界面语言不会改写原信、草稿或历史结果，也不会自动重新调用模型。部分历史记录会保留原文。\n'
        '- 修复部分旧邮件补齐排版后正文可能空白的问题。原有的外部图片授权和邮件内容隔离规则保持不变。\n'
        '- 改进回复与转发引文、安全风险提示和权限记录的中英文显示。审批仍按原邮箱范围和授权执行。\n'
        '- 在「关于 Owl」查看暂时无法安装更新的原因。保存并关闭草稿、处理设置更改或等待同步结束后，安装按钮会自动恢复，无需关闭底栏提示。请再次点击安装并确认，程序不会自动安装。\n\n'
        '## 升级提示\n\n'
        '升级前请保存草稿，等待同步完成，并[备份数据目录](https://github.com/syngtu-com/owl/blob/v2.0.5/docs/user-guide.md#数据目录与备份)。'
        '从旧版手动升级时，请从托盘或菜单栏退出 Owl。macOS 打开 DMG 并替换「应用程序」中的 Owl，Windows x64 使用原账户覆盖安装。'
        '保留原有数据目录和自定义路径。如需回退，请使用升级前的备份。\n\n'
    ),
    'v2.0.4': (
        '## 企业邮箱、邮件翻译与历史邮件浏览\n\n'
        '- 改进企业邮箱的 IMAP 实时监听检测，按邮箱记住兼容性结果。监听不可用时继续定时收信。在「设置 → 邮箱管理 → 同步详情」可分别查看下次收信和监听检测时间，也可手动重新检测。\n'
        '- 修复部分图文邮件在翻译后丢失排版的问题。译文和双语对照会尽量保留原信的标题、段落和版式。查看已有译文或摘要不会再次调用模型。\n'
        '- 统一收件箱按滚动位置分批加载。修复阅读较早邮件时关闭设置后列表可能空白的问题。搜索、排序和四象限仍覆盖所选邮箱中全部匹配的本地邮件。\n'
        '- 助手历史、智能报告、活动记录和安全中心按需读取详情。较长会话可点击「查看更早的对话」继续向前浏览。收信规则、通知和定时报告继续按原设置运行。\n\n'
        '## 升级提示\n\n'
        '请先保存草稿，从托盘或菜单栏退出 Owl，并[备份数据目录](https://github.com/syngtu-com/owl/blob/v2.0.4/docs/user-guide.md#数据目录与备份)。'
        'macOS 打开 DMG 并替换「应用程序」中的 Owl，Windows x64 使用原账户覆盖安装。保留原有数据目录和自定义路径。'
        '首次打开会升级本地数据库并分批整理邮件索引，历史邮件较多时可能需要一些时间。如需回退，请使用升级前的备份。'
        '旧译文缺少段落对应信息时仍可能显示为文本，重新翻译可能产生模型费用。\n\n'
    ),
    'v2.0.3': (
        '## 智能同步与 Token 用量显示\n\n'
        '- 修复部分企业邮箱开启智能同步后反复失败、频繁重试的问题。实时监听异常时，受影响的邮箱会改用定时收信，并自动尝试恢复监听。\n'
        '- 在「设置 → 邮箱管理 → 同步详情」可为单个邮箱选择收信方式，查看最近的同步记录并复制诊断信息。默认跟随全局设置，原有收信规则和通知设置继续生效。\n'
        '- 多邮箱独立安排收信，限制常驻连接和并发数量。等待验证码时，可刷新目标邮箱，支持连接复用的轮询邮箱会短时加快检查。\n'
        '- 在「AI 助手 → 用量与限额」用 K、M、B、T 显示较大的 Token 用量。悬停可查看完整数值，限额与预警仍按原始用量计算。\n\n'
        '## 升级提示\n\n'
        '请先保存草稿，从托盘或菜单栏退出 Owl，并[备份数据目录](https://github.com/syngtu-com/owl/blob/v2.0.3/docs/user-guide.md#数据目录与备份)。'
        'macOS 从 DMG 拖入应用程序并替换旧版。Windows x64 使用原账户覆盖安装。保留原有数据目录与自定义路径。'
        '收信速度取决于邮箱服务和网络。遇到服务商限流时请等待重试，若提示授权失效，请在邮箱管理中检查登录设置。\n\n'
    ),
    'v2.0.2': (
        '## 智能同步与双语阅读\n\n'
        '- 默认使用智能同步，各邮箱独立检查新邮件，限制总并发。支持 IMAP IDLE 时优先实时监听，无法监听时动态调整检查间隔。'
        '在「设置 → 邮箱管理 → 收信与同步」可更改方式，原有收信规则和通知设置继续生效。\n'
        '- 在「邮箱管理」展开「查看跳过的邮件」，按需补同步单封邮件。常规同步上限仍为 16 MiB，手动选择的单封原信最多 32 MiB。\n'
        '- 旧邮件缺少排版时优先使用本机保存的内容。支持回读的邮箱可按提示补齐原信排版，远程图片仍遵循原有权限。\n'
        '- 翻译和双语对照尽量保留邮件排版。在「阅读选项」可将默认的「原文优先」改为「译文优先」，切换顺序无需重新翻译。\n'
        '- 统一阅读、写信、待办和设置中的按钮名称。「段落对照」可逐段复制原文和译文，点「原始排版」可切回图文视图。\n\n'
        '## 升级提示\n\n'
        '请先保存草稿，从托盘或菜单栏退出 Owl，并[备份数据目录](https://github.com/syngtu-com/owl/blob/v2.0.2/docs/user-guide.md#数据目录与备份)。'
        'macOS 从 DMG 拖入应用程序并替换旧版。Windows x64 使用原账户覆盖安装。保留原有数据目录与自定义路径。'
        '收信延迟取决于邮箱服务和网络。缺少排版信息的旧译文可能仍以文本显示，重新翻译可能产生模型费用。\n\n'
    ),
    'v2.0.1': (
        '## 邮件阅读与同步修复\n\n'
        '- 修复旧版邮件升级后部分远程图片无法加载的问题。持续授权的普通图片可复用本机缓存，访问前仍核对原信与权限。\n'
        '- 在阅读区直接总结、翻译和选择目标语言，不会为这些操作新建助手会话。有可用译文时，从摘要也能切到双语对照。\n'
        '- 在「设置 → 邮箱管理」点击邮箱右侧的同步按钮可单独收信。部分同步时显示跳过原因，联动异常与收信结果分别保留。\n\n'
        '## 升级提示\n\n'
        '请先保存草稿，从托盘或菜单栏退出 Owl，并[备份数据目录](https://github.com/syngtu-com/owl/blob/v2.0.1/docs/user-guide.md#数据目录与备份)。'
        'macOS 从 DMG 拖入应用程序并替换旧版。Windows x64 使用原账户覆盖安装。保留原有数据目录与自定义路径。'
        '已有聊天记录继续保留。仅在助手中生成的回答不会自动关联到原信，重新生成译文可能产生模型费用。\n\n'
    ),
    'v2.0.0': (
        '## Owl 2.0 · 从收件到跟进\n\n'
        '- 统一收件箱可查看全部、多个或单个邮箱。支持四象限优先级、未读优先和保存排序偏好。\n'
        '- 从邮件四象限创建待办，在待办看板设置提醒。日报与周报可回看来源邮件。\n'
        '- AI 助手可停靠或独立打开。按邮箱配置自动化，查看处理记录，核对回复草稿后再发送。\n'
        '- 在安全防护设置风险检测与垃圾邮件过滤，在安全中心复核受限内容。\n\n'
        '[图文手册](https://github.com/syngtu-com/owl/blob/v2.0.0/docs/user-guide.md) · '
        '[安全说明](https://github.com/syngtu-com/owl/blob/v2.0.0/docs/security-center.md)\n\n'
        '## 桌面界面与邮件阅读\n\n'
        '- 改用 Tauri 2、Vue 3 和 TypeScript，保留 Rust 邮箱服务与本机存储。\n'
        '- 三栏阅读、隔离的 HTML 正文、富文本草稿与自定义配色。外部图片仍需授权。\n'
        '- 收件解析、邮件排版清洗和图片转码改在独立受限进程中执行。按需启动，连续处理时复用，空闲 5 秒后自动退出。隔离失败时跳过相关内容，保留服务器原信。\n\n'
        '## 窗口与后台运行\n\n'
        '- macOS 修复原生确认单关闭后焦点恢复的时序问题。助手历史搜索框可直接输入，查询返回时不会抢回焦点。\n'
        '- Windows 优化托盘重开。关闭窗口后释放页面和阅读缓存，短时间内复用 WebView2 创建环境。同步、提醒和自动化继续按设置运行。\n\n'
        '## 从 v1.0.6 升级 / Upgrading from v1.0.6\n\n'
        '1. 保存草稿，从托盘或菜单栏退出 Owl。[备份实际数据目录](https://github.com/syngtu-com/owl/blob/v2.0.0/docs/user-guide.md#数据目录与备份)。使用自定义路径时也要保留初始目录。\n'
        '2. macOS 打开 DMG，拖入“应用程序”并替换。Windows x64 需要 WebView2 运行时，使用原账户运行安装程序覆盖旧版，从开始菜单启动。\n'
        '3. 正式版沿用原数据位置，无需重新导入。核对邮箱、草稿、附件和自动化范围。若出现空邮箱，请先检查存储位置，避免两个版本同时使用同一目录。\n\n'
        'Save drafts, quit Owl from the tray or menu bar, and back up your data. Keep both the original and custom data folders. '
        'On macOS, drag Owl from the DMG into Applications and replace the previous app. '
        'On Windows x64, install WebView2 if needed, run Setup under the same user account, then launch Owl from Start. '
        'Check your accounts, drafts, attachments and rules. Do not run both versions against the same folder.\n\n'
    ),
    'v1.0.6': (
        '## Microsoft 邮箱登录与应用配置\n\n'
        '- Owl 正式版已预置 Microsoft 登录，无需自备客户端 ID。Outlook.com、Hotmail、MSN、Live 选「Outlook / Hotmail」，工作或学校邮箱选「Microsoft 365」，在浏览器确认账号并授权。\n'
        '- 企业邮箱也可在查找配置后确认 Microsoft 365 登录。支持个人和组织、仅个人、仅组织、指定租户四种登录范围。\n'
        '- 在「设置 → 邮箱管理 → 应用配置」保存本机模板，多个邮箱可复用客户端 ID 和登录范围。移除模板会保留邮箱及授权。\n'
        '- 浏览器回调不便时，可使用设备代码登录。两种方式共用应用配置。组织策略可能要求管理员审批或限制设备代码。\n'
        '- 组织可预设应用和租户、关闭设备代码登录。已有授权默认沿用原登录范围。启用组织限制后，不符合要求的邮箱需重新授权。\n\n'
        '## 自定义配色\n\n'
        '- 在「设置 → 外观」为强调色、侧栏、邮件列表和阅读区选色，预览后保存。标题栏调色板可随时切换，切回内置主题也会保留自定义配色。\n\n'
        '## 排查收发权限\n\n'
        '- 编辑已授权的邮箱，可分别验证 IMAP 收件箱访问和 SMTP 认证，不下载正文或投递测试邮件。\n'
        '- 改进应用 ID、租户、回调地址、管理员审批及登录过期等提示。授权错误不显示服务商返回的原始描述。\n\n'
        '## 安装与升级 / Installation and updates\n\n'
        '先保存工作并备份数据。可从「设置 → 关于 Owl」检查更新，或核对下载文件的 SHA-256 后手动安装。'
        '手动安装前从托盘或菜单栏退出旧版。macOS 将 Owl 拖入「应用程序」，Windows 运行安装程序。\n\n'
        'Back up your data. Check for updates in Settings → About Owl or verify the installer checksum. '
        'Quit Owl before manual installation. Drag Owl to Applications on macOS or run the Windows installer. '
        'Microsoft sign-in is built in. Choose Outlook / Hotmail for personal accounts or Microsoft 365 for work and school accounts.\n\n'
    ),
    'v1.0.5': (
        '## 外观新增三套主题\n\n'
        '- 新增黑紫配色的「曜夜紫」、冷色调的「深海蓝」和暖色调的「琥珀棕」，保留「晨雾白」「夜枭黑」和「跟随系统」。\n'
        '- 点击右上角调色板或进入「设置 → 外观」即可切换。三栏同步换色，重启后保留选择。\n'
        '- 选用「松石绿」的用户升级后会自动切换到浅色的「琥珀棕」，列表密度和头像偏好保持不变。\n\n'
        '## 更快地连接邮箱\n\n'
        '- 输入地址即可在本机识别常见邮箱。QQ、网易和 iCloud 等提供服务商入口、授权码提示和手动粘贴。\n'
        '- 企业用户可主动查找配置。仅将域名发送到 Cloudflare DNS 与 Thunderbird，确认服务器后再登录。\n'
        '- 添加前可单独选择代理，分别检查 IMAP 和 SMTP 加密连接。验证收件箱后在后台同步，可继续添加其他邮箱。\n'
        '- 重复地址可更新原授权，保留原账号和草稿。同步出错时可从邮箱管理重新登录。\n'
        '- 本版未预置官方 OAuth 应用。使用自有桌面配置可通过 Google 或 Microsoft 授权并识别地址。'
        'Gmail 也可使用应用专用密码。组织账号须由管理员允许相应协议。\n\n'
        '## 原生邮件阅读\n\n'
        '- 修复 GitHub Actions 等多层表格通知直接退回纯文本的问题。改进通知卡片、账单、状态列、窄栏和简单矢量图形。独立链接按钮可点整个按钮区域。\n'
        '- 改进会议邀请、多栏简报、验证码、配送进度和往来引用的排版。\n'
        '- 图片未授权时保留正文排版，网址收起查询参数和过长路径。保留原有图片防护和链接确认。\n'
        '- 自动重排可兼容的旧缓存。旧版只保留纯文本的邮件可点「读取 HTML」只读获取原信。隐藏到托盘释放重排缓存。\n'
        '- 改进边框、字距、列表、深浅色模板和多分辨率图片。支持手动收起文末引用和签名。手动加载的小型 GIF 可播放，开启减少动态效果后显示静态图片。\n\n'
        '## AI 回答与排版\n\n'
        '- 独立原生渲染模块 owl-render。邮件和助手共享 GPUI Kit 的只读文字组件，保留原信链接确认、图片权限和双语对照。\n'
        '- 普通对话支持逐步显示、长回答折叠、代码高亮与复制、常用公式和简单 Mermaid 图表。未支持的语法保留原文。\n\n'
        '## 在设置中使用 AI 助手\n\n'
        '- 进入设置保留已打开的助手和未发送输入，也可直接从标题栏打开。\n'
        '- 「设置指南」支持离线查找，点「询问 AI」才调用当前模型。指南不附带邮件、表单内容或原对话，请勿输入凭据。\n\n'
        '## 安装与升级 / Installation and updates\n\n'
        '请先保存工作并备份本地数据。可在「设置 → 关于 Owl」检查更新，或下载并核对 SHA-256。'
        '手动升级前从托盘或菜单栏退出旧版。macOS 将 Owl 拖入「应用程序」，Windows 运行安装程序。'
        '已有邮箱无需重新添加。\n\n'
        'Save your work and back up local data. Check for updates in Settings → About Owl or verify the downloaded installer against its SHA-256 checksum. '
        'For manual upgrades, quit Owl from the tray or menu bar first. Drag Owl to Applications on macOS or run the Windows installer. '
        'Existing accounts are retained. Browser sign-in requires your own desktop OAuth configuration.\n\n'
    ),
    'v1.0.4': (
        '## 关闭窗口后，Owl 继续处理邮件\n\n'
        '- 开启「设置 → 通知管理」中的后台运行后，关窗会先隐藏界面、清理邮件预览和图片缓存。'
        '约一秒后，Owl 会在保存非空草稿后释放主窗口和渲染资源。快速唤回可直接继续操作。\n'
        '- 邮箱同步、未读角标、到期提醒和已启用的自动化规则及定时报告继续按原设置运行。'
        '从托盘、菜单栏、Dock 或 Windows 快捷方式可恢复原会话。选择「退出」可停止后台运行。\n'
        '- 恢复窗口后可以继续编辑邮件、待办和设置。草稿保存失败时会重新显示窗口并保留编辑内容。'
        '正在处理附件时会等操作完成。输入法组字或扩展页面需要原窗口时，Owl 会暂时保留隐藏窗口。\n'
        '- Windows 托盘和重复启动唤醒已独立于主窗口。安装程序也能识别只在后台运行的 Owl，并请求正常退出。\n\n'
        '## 安装与升级 / Installation and updates\n\n'
        '请先保存工作并备份本地数据。在「设置 → 关于 Owl」检查更新，或从下表下载并核对 SHA-256。'
        '手动升级前，请从托盘或菜单栏退出旧版。macOS 打开 DMG，将 Owl 拖入「应用程序」。'
        'Windows 运行安装程序，安装后从开始菜单启动，避免同时运行旧便携版。\n\n'
        '从本版起，macOS 正式包使用固定自签名证书。从旧版升级时，系统仍可能再次请求钥匙串授权。'
        '无需安装额外的根证书。\n\n'
        'Save your work and back up your data. Check for updates in Settings → About Owl, or download the installer below and verify its SHA-256 checksum. '
        'For a manual upgrade, quit Owl from the tray or menu bar first. On macOS, open the DMG and drag Owl to Applications. '
        'The new self-signed certificate may prompt macOS to request Keychain access again. '
        'On Windows, run setup and launch Owl from Start. Do not run an older portable copy at the same time.\n\n'
    ),
    'v1.0.3': (
        '## 网络连接、后台运行与更新检查\n\n'
        '- 新增「设置 → 代理设置」。可按邮箱选择系统代理、HTTP CONNECT 或 SOCKS5，'
        '添加邮箱时即可启用，适用于授权令牌交换与刷新、收发邮件及服务器操作联动。'
        '「测试收件」只检查 IMAP 加密连接，不登录邮箱。\n'
        '- 修复 Windows 重复打开快捷方式时可能出现的目录锁报错。关闭到托盘后，再次打开快捷方式可唤回原窗口。\n'
        '- 隐藏到托盘或菜单栏后暂停主界面渲染，释放邮件图片、预览和排版缓存，保留编辑状态、同步和提醒。\n'
        '- 「设置 → 通知管理」中的新到未读邮件、待办到期、未读角标和关闭窗口后继续运行默认开启。'
        '可逐项关闭，升级保留已保存的选择。系统通知仍需操作系统授权。\n'
        '- GitHub API 限流或请求失败时，改从同一官方仓库的稳定版页面检查更新，保留安装包大小和 SHA-256 校验。\n\n'
        '## 凭据访问与界面修复\n\n'
        '- 启动时按需解锁凭据库，同一次解锁会话内的多个邮箱和 AI 任务共用主密钥。'
        '自动同步、收件规则和定时报告不再读取或清理旧版系统凭据。'
        '可在「设置 → 凭据安全」查看本次运行的主密钥读取、旧凭据读取和清理次数。\n'
        '- macOS 菜单栏和 Windows 系统托盘改用 Owl 猫头鹰图标。'
        '菜单栏图标随系统明暗变化，Windows 的未读数保留在任务栏角标和托盘悬浮提示中。\n'
        '- 修复邮件自动化等页面的开关在关闭时仍显示开启颜色的问题。'
        '三套皮肤均使用灰色表示关闭，主题色表示开启。\n\n'
        '## 使用提示\n\n'
        '如果升级后显示「待迁移」，请在「设置 → 凭据安全」迁移旧凭据。'
        '也可手动同步以迁移对应邮箱的凭据。迁移时系统可能单独请求授权。\n\n'
        '手动代理仅支持免认证连接，失败时不会改为直连。系统代理不执行 PAC 脚本。'
        '使用 VPN 请先在系统中连接，分流由系统控制。浏览器授权页使用浏览器自身的网络设置。\n\n'
        '## 安装与升级 / Installation\n\n'
        '请先备份数据并保存工作。可在「设置 → 关于 Owl」检查更新。'
        '旧版若提示无法获取稳定版，请从下表手动下载安装包，核对摘要并从托盘或菜单栏退出旧版。'
        'macOS 打开 DMG，将 Owl 拖入「应用程序」。Windows 运行安装程序，安装后从开始菜单打开，避免同时运行旧便携版。\n\n'
        'Back up your data and save your work. Check for updates in Settings → About Owl. '
        'If the old version cannot find the stable release, download the installer below, verify its checksum and quit Owl from the tray or menu bar. '
        'On macOS, open the DMG and drag Owl to Applications. On Windows, run setup and launch Owl from the Start menu. '
        'Do not run an older portable copy at the same time.\n\n'
    ),
    'v1.0.2': (
        '## 本次更新\n\n'
        '- 修复 Windows 安装后重复启动遇到目录锁的问题。再次启动会尝试唤回已有窗口。\n'
        '- 新增 macOS 菜单栏和 Windows 系统托盘，可打开、同步和退出。\n'
        '- 在「设置 → 通知管理」分别开启新到未读邮件、待办到期、未读角标与后台运行。四项默认关闭，待办系统提醒需要重新开启。\n'
        '- macOS 安装镜像只显示 Owl 和应用程序入口，许可文件保留在应用内。\n\n'
        '## 安装与升级 / Installation\n\n'
        '请先备份数据、保存工作并退出旧版。macOS 打开 DMG，将 Owl 拖到应用程序。Windows 运行安装程序，按提示退出旧版，若退出失败请检查后台任务并从托盘退出后重试。安装后从开始菜单打开，勿同时运行旧便携版。\n\n'
        'Back up your data, save your work and quit Owl. On macOS, open the DMG and drag Owl to Applications. '
        'On Windows, run setup and allow Owl to exit. If needed, finish pending work, quit from the tray and retry. '
        'Launch from the Start menu without running an older portable copy.\n\n'
    ),
    'v1.0.1': (
        '## 本次更新\n\n'
        '- 修复 Windows 标题栏点击无响应的问题，设置、搜索、同步等按钮可以独立操作。\n'
        '- 保留三栏布局，新增晨雾白、夜枭黑、松石绿和跟随系统，支持调整列表密度与头像显示。\n'
        '- 邮箱筛选勾选后立即生效，点击外部或按 Esc 收起。\n'
        '- 新增应用内升级和升级缓存自动回收，可在「设置 → 本地存储」查看并清理缓存。\n\n'
        '**从 v1.0.0 升级**　请先备份本地数据、退出 Owl，再手动安装下方对应平台的版本。'
        '从 v1.0.1 开始，可在「设置 → 关于 Owl」检查后续稳定版，下载和安装均需确认。\n\n'
        '## 下载与安装\n\n'
    ),
}


def download_table(tag):
    """固定链接指向本次版本，避免历史发布页误导用户下载其他版本。"""
    root = f'https://github.com/{PUBLIC}/releases/download/{tag}'
    base = f'{root}/Owl-{tag}'
    return ('| 平台 | 推荐安装 | ZIP 压缩包 |\n'
            '| --- | --- | --- |\n'
            f'| macOS 13+ Apple Silicon | [下载 DMG]({base}-macos-arm64.dmg) | [Mac ZIP]({base}-macos-arm64.zip) |\n'
            f'| Windows x64 | [下载安装程序]({base}-windows-x64-setup.exe) | [Windows ZIP]({base}-windows-x64.zip) |\n\n'
            f'请核对同名 `.sha256` 或 [SHA256SUMS.txt]({root}/{SUMS})，升级前备份数据。\n\n')


def publish(api, tag, pin, files):
    """校验公开提交后创建草稿，所有上传结果核对成功才公开。"""
    repo = api('GET', '')
    require(repo['full_name'] == PUBLIC and repo['private'] is False, '发布仓库错误')
    comparison = api('GET', f'/compare/{pin}...main')
    require(comparison['status'] in ('ahead', 'identical') and
            comparison['base_commit']['sha'] == pin, '源码提交尚未进入公开 main')
    check_tag(api, tag, pin)
    check_conflicts(api, tag)
    # 标签已存在。显式指定旧提交可能触发额外的工作流写权限检查。
    # 只使用已核对的轻量标签，在每次改变发布状态前重新确认其指向。
    check_tag(api, tag, pin)
    prerelease = '-' in tag
    draft = api('POST', '/releases', {
        'tag_name': tag, 'name': 'Owl ' + tag,
        'body': (RELEASE_NOTES.get(tag, '') + download_table(tag) +
                 'macOS 包未使用 Apple Developer ID 签名和公证，系统可能阻止首次打开。'
                 '请核实来源并参阅 [Apple 安全说明](https://support.apple.com/zh-cn/102445)。\n\n'
                 f'公开源码对应提交 {pin}。授权范围见随包文件。'),
        'draft': True, 'prerelease': prerelease,
    })
    require(draft['draft'] and draft['tag_name'] == tag and draft['prerelease'] is prerelease,
            '创建草稿失败')
    check_tag(api, tag, pin)
    path = '/releases/' + str(int(draft['id']))
    expected = {}
    for file in files:
        result = api('POST', f'{path}/assets?name={file.name}', file)
        require(result['name'] == file.name and result['state'] == 'uploaded' and
                result['size'] == file.stat().st_size, '上传结果异常')
        digest = 'sha256:' + hashlib.sha256(file.read_bytes()).hexdigest()
        require(result.get('digest') == digest, '上传摘要不匹配')
        expected[file.name] = ('uploaded', file.stat().st_size, digest)
    check_tag(api, tag, pin)
    current = api('GET', path)
    actual = {a['name']: (a['state'], a['size'], a.get('digest')) for a in current['assets']}
    require(current['draft'] and current['tag_name'] == tag and current['prerelease'] is prerelease and
            len(current['assets']) == len(expected) and actual == expected, '草稿内容异常')
    check_tag(api, tag, pin)
    result = api('PATCH', path, {'draft': False})
    require(result['draft'] is False and result['tag_name'] == tag and result['prerelease'] is prerelease
            and result['id'] == draft['id'], '发布结果异常，请核对远端发行记录')


def main():
    """默认只验证文件，显式发布时还需核验事件和令牌。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tag', required=True)
    parser.add_argument('--revision', required=True)
    parser.add_argument('--publish', action='store_true')
    args = parser.parse_args()
    tag, pin = metadata(args.tag, args.revision)
    if args.publish:
        require(os.environ.get('GITHUB_SHA') == pin and os.environ.get('GITHUB_REF') == 'refs/tags/' + tag,
                '工作流提交或标签不匹配')
    files = assets(ROOT, tag, pin)
    print(tag, pin, *(f.name for f in files))
    if args.publish:
        require(os.environ.get('GITHUB_EVENT_NAME') == 'push' and os.environ.get('GITHUB_TOKEN'),
                '缺少发布事件或授权')
        check_event(json.loads(Path(os.environ['GITHUB_EVENT_PATH']).read_text(encoding='utf-8')), tag, pin)
        publish(github, tag, pin, files)


if __name__ == '__main__':
    main()
