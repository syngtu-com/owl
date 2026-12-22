#!/usr/bin/env python3
"""从项目 PNG 图标生成 macOS ICNS 与 Windows ICO，覆盖 assets 中对应图标。

依赖 macOS 的 sips 和 iconutil，中间 PNG 存放于自动清理的临时目录。
原始代码版权归 Andersen，按 Apache-2.0 许可使用。Owl 修改部分版权归四川方寸星图科技有限公司。
"""
from pathlib import Path
import struct
import shutil
import subprocess
import tempfile


def compress_icon(data, temp):
    """仅压缩系统已生成的 PNG 条目，原样保留 Finder 的 ARGB 小图与其他元数据。"""
    if not shutil.which('xcrun'):
        return data
    tool = subprocess.run(['xcrun', '--find', 'pngcrush'], capture_output=True, text=True)
    if tool.returncode:
        return data
    offset = 8
    body = bytearray()
    cache = {}
    while offset < len(data):
        tag, length = struct.unpack_from('>4sI', data, offset)
        if tag == b'TOC ' or length <= 8 or offset + length > len(data):
            return data  # 保留带独立偏移表或未知布局的系统产物
        payload = data[offset + 8:offset + length]
        if payload.startswith(b'\x89PNG\r\n\x1a\n'):
            if payload not in cache:
                src = temp / f'raw-{offset}.png'
                dst = temp / f'compressed-{offset}.png'
                src.write_bytes(payload)
                subprocess.run([tool.stdout.strip(), '-q', str(src), str(dst)], check=True)
                cache[payload] = min(payload, dst.read_bytes(), key=len)
            payload = cache[payload]
        body.extend(struct.pack('>4sI', tag, len(payload) + 8))
        body.extend(payload)
        offset += length
    return struct.pack('>4sI', b'icns', len(body) + 8) + body


# 从脚本位置定位仓库根目录，不依赖执行命令时的工作目录。
root = Path(__file__).resolve().parent.parent
# 项目维护的应用图标源文件，所有分辨率均由此生成。
source = root / 'assets' / 'owl-icon.png'
with tempfile.TemporaryDirectory(prefix='owl-icon-') as temp:
    iconset = Path(temp) / 'Owl.iconset'
    iconset.mkdir()
    # points 为逻辑尺寸，density 为像素密度；同时生成标准和 Retina 图标。
    for points in [16, 32, 128, 256, 512]:
        for density in [1, 2]:
            size = points * density
            suffix = '@2x' if density == 2 else ''
            output = iconset / f'icon_{points}x{points}{suffix}.png'
            subprocess.run(['sips', '-z', str(size), str(size), str(source), '--out', str(output)], check=True, stdout=subprocess.DEVNULL)
    # 让系统编码 Finder 列表使用的 16、32 像素图层。手写 icp4/icp5 PNG 在部分系统解码为噪点。
    native_icon = Path(temp) / 'Owl.icns'
    subprocess.run(['iconutil', '-c', 'icns', '-o', str(native_icon), str(iconset)], check=True)
    (root / 'assets' / 'Owl.icns').write_bytes(compress_icon(native_icon.read_bytes(), Path(temp)))
    # Windows 10/11 支持 ICO 内嵌 PNG；目录中 0 表示 256 像素。
    images = []
    for size in [16, 32, 48, 64, 128, 256]:
        output = iconset / f'windows-{size}.png'
        subprocess.run(['sips', '-z', str(size), str(size), str(source), '--out', str(output)], check=True, stdout=subprocess.DEVNULL)
        images.append((size, output.read_bytes()))
    offset = 6 + 16 * len(images)
    directory = bytearray(struct.pack('<HHH', 0, 1, len(images)))
    for size, data in images:
        directory.extend(struct.pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    (root / 'assets' / 'Owl.ico').write_bytes(bytes(directory) + b''.join(data for _, data in images))
print(root / 'assets' / 'Owl.icns')
print(root / 'assets' / 'Owl.ico')

# 标题栏与 Dock 共用同一图源。
subprocess.run(['sips', '-z', '96', '96', str(source), '--out', str(root / 'assets' / 'owl.png')], check=True)
