#!/usr/bin/env python3
"""Regenerate assets/textures/grain-bg.bgra from assets/textures/grain-bg.png.

The browser paints the window backdrop's grain from premultiplied BGRA pixels
(`KrWindowBackdrop::grain`). This decodes the indexed PNG with the same rules
as KryptonUI's generator: hard-light grayscale becomes a black or white alpha
overlay. Each pixel is one little-endian 0xAARRGGBB word, i.e. B, G, R, A bytes.
Writes only when the bytes change.
"""
from pathlib import Path
import struct
import zlib


def decode(data: bytes) -> tuple[int, int, bytes]:
    assert data[:8] == b'\x89PNG\r\n\x1a\n'
    offset, compressed, palette, transparency = 8, bytearray(), b'', b''
    width = height = 0
    while offset < len(data):
        size, kind = struct.unpack('>I4s', data[offset:offset + 8])
        chunk = data[offset + 8:offset + 8 + size]
        if kind == b'IHDR':
            width, height, depth, color, _, _, interlaced = struct.unpack('>IIBBBBB', chunk)
            assert (depth, color, interlaced) == (8, 3, 0)
        elif kind == b'PLTE':
            palette = chunk
        elif kind == b'tRNS':
            transparency = chunk
        elif kind == b'IDAT':
            compressed.extend(chunk)
        offset += size + 12
    raw = zlib.decompress(compressed)
    previous = bytearray(width)
    indices = bytearray()
    offset = 0
    for _ in range(height):
        filter_type = raw[offset]
        row = bytearray(raw[offset + 1:offset + 1 + width])
        offset += width + 1
        for x in range(width):
            left, up = (row[x - 1] if x else 0), previous[x]
            upper_left = previous[x - 1] if x else 0
            if filter_type == 1:
                predictor = left
            elif filter_type == 2:
                predictor = up
            elif filter_type == 3:
                predictor = (left + up) // 2
            elif filter_type == 4:
                p = left + up - upper_left
                a, b, c = abs(p - left), abs(p - up), abs(p - upper_left)
                predictor = left if a <= b and a <= c else up if b <= c else upper_left
            else:
                assert filter_type == 0
                predictor = 0
            row[x] = (row[x] + predictor) & 255
        indices.extend(row)
        previous = row
    colors = []
    for i in range(len(palette) // 3):
        r, g, b = palette[i * 3:i * 3 + 3]
        alpha = transparency[i] if i < len(transparency) else 255
        if alpha == 0:
            colors.append(0)
            continue
        assert r == g == b, 'Visible grain pixels must be grayscale'
        strength = round(abs(2 * r - 255) * alpha / 255)
        rgb = strength if r >= 128 else 0
        colors.append((strength << 24) | (rgb << 16) | (rgb << 8) | rgb)
    pixels = b''.join(struct.pack('<I', colors[i]) for i in indices)
    return width, height, pixels


def main() -> None:
    root = Path(__file__).resolve().parents[1]
    textures = root / 'assets' / 'textures'
    width, height, pixels = decode((textures / 'grain-bg.png').read_bytes())
    assert len(pixels) == width * height * 4
    output = textures / 'grain-bg.bgra'
    if not output.is_file() or output.read_bytes() != pixels:
        output.write_bytes(pixels)


if __name__ == '__main__':
    main()
