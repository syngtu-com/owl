#!/usr/bin/env python3
"""用同一张原图生成 Finder、Windows 和标题栏图标。

@author Andersen
"""
from functools import lru_cache
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile

# 图标原图与跨平台产物的存放位置。
ASSETS = Path(__file__).resolve().parents[1] / 'assets'
# 用于识别可压缩图片层的文件签名。
PNG = b'\x89PNG\r\n\x1a\n'
# 苹果图标块的类型和大端总长度。
CHUNK = struct.Struct('>4sI')
# 视窗图标目录中的尺寸、色深、长度与偏移布局。
ENTRY = struct.Struct('<BBBBHHII')


def encode_ico(images):
    """ICO 目录内的偏移从文件起始处计算，256 像素用字节零表示。"""
    header = struct.pack('<HHH', 0, 1, len(images))
    pixels = bytearray()
    directory = bytearray(header)
    start = len(header) + ENTRY.size * len(images)
    for width, png in images:
        if not 1 <= width <= 256 or not png.startswith(PNG):
            raise ValueError('ICO 需要 1 到 256 像素的 PNG')
        side = width & 255
        directory.extend(ENTRY.pack(side, side, 0, 0, 1, 32, len(png), start + len(pixels)))
        pixels.extend(png)
    return bytes(directory + pixels)


def optimize_icns(data, shrink):
    """仅缩小 PNG 图层，保持原生 ARGB 图层。含偏移表或未知布局时保留完整原件。"""
    if len(data) < CHUNK.size or CHUNK.unpack_from(data) != (b'icns', len(data)):
        return data
    output = bytearray(CHUNK.size)
    cursor = CHUNK.size
    while cursor < len(data):
        if len(data) - cursor < CHUNK.size:
            return data
        tag, size = CHUNK.unpack_from(data, cursor)
        end = cursor + size
        if tag == b'TOC ' or size <= CHUNK.size or end > len(data):
            return data
        layer = data[cursor + CHUNK.size:end]
        if layer.startswith(PNG):
            candidate = shrink(layer)
            if candidate.startswith(PNG) and len(candidate) < len(layer):
                layer = candidate
        output.extend(CHUNK.pack(tag, CHUNK.size + len(layer)))
        output.extend(layer)
        cursor = end
    CHUNK.pack_into(output, 0, b'icns', len(output))
    return bytes(output)


def build(assets):
    """从同一原图生成两平台图标和标题栏资源。"""
    with tempfile.TemporaryDirectory(prefix='owl-icons-') as tmp:
        work = Path(tmp)
        iconset = work / 'Owl.iconset'
        iconset.mkdir()

        @lru_cache(None)
        def raster(width):
            """按像素宽度复用等比栅格化结果，避免重复缩放。"""
            dest = work / f'{width}.png'
            subprocess.run(['sips', '-z', str(width), str(width), str(assets / 'owl-icon.png'),
                            '--out', str(dest)], stdout=subprocess.DEVNULL, check=True)
            return dest.read_bytes()

        for points in (16, 32, 128, 256, 512):
            for suffix, scale in [('', 1), ('@2x', 2)]:
                icon = iconset / f'icon_{points}x{points}{suffix}.png'
                icon.write_bytes(raster(points * scale))
        native = work / 'Owl.icns'
        subprocess.run(['iconutil', '--convert', 'icns', '--output', str(native), str(iconset)], check=True)
        mac = native.read_bytes()
        if shutil.which('xcrun'):
            tool = subprocess.run(['xcrun', '--find', 'pngcrush'], capture_output=True, text=True)
            if tool.returncode == 0:
                @lru_cache(None)
                def shrink(png):
                    """在临时目录无损压缩单个图片层，原始图标保持不变。"""
                    source, result = work / 'raw.png', work / 'small.png'
                    source.write_bytes(png)
                    result.unlink(missing_ok=True)
                    subprocess.run([tool.stdout.strip(), '-q', str(source), str(result)], check=True)
                    return result.read_bytes()

                mac = optimize_icns(mac, shrink)
        windows = encode_ico([(w, raster(w)) for w in (16, 32, 48, 64, 128, 256)])
        for name, data in [('Owl.icns', mac), ('Owl.ico', windows), ('owl.png', raster(96))]:
            (assets / name).write_bytes(data)
            print(assets / name)


if __name__ == '__main__':
    build(ASSETS)
