"""Generate the checked-in Boost palette frame texture.

It is the native editor's hue wheel (`ThemePattern::HueWheel`): one pixel per
DIP of the 150-DIP palette, each the spectrum colour at the pixel's top-left
corner (`boost_spectrum_color` in `kr_core::presentation::boost`).
"""

from math import atan2, floor, pi
from pathlib import Path
from struct import pack
from zlib import compress, crc32

SIDE = 150
HUE_OFFSET = 100 / 360
LIGHTNESS = 0.55


def chunk(tag, payload):
    return pack(">I", len(payload)) + tag + payload + pack(">I", crc32(tag + payload))


def hsl(hue, saturation, lightness):
    hue -= floor(hue)
    amplitude = saturation * min(lightness, 1 - lightness)

    def channel(offset):
        k = (offset + hue * 12) % 12
        value = lightness - amplitude * max(-1.0, min(1.0, min(k - 3, 9 - k)))
        return floor(255 * value + 0.5)

    return channel(0), channel(8), channel(4)


def texture():
    pixels = bytearray()
    for y in range(SIDE):
        pixels.append(0)
        for x in range(SIDE):
            angle = atan2(y / SIDE - 0.5, x / SIDE - 0.5)
            pixels.extend(hsl(angle / (2 * pi) + HUE_OFFSET, 1.0, LIGHTNESS))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", pack(">IIBBBBB", SIDE, SIDE, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", compress(pixels, 9))
        + chunk(b"IEND", b"")
    )


if __name__ == "__main__":
    output = Path(__file__).resolve().parents[1] / "assets" / "textures" / "boost-palette.png"
    image = texture()
    if not output.is_file() or output.read_bytes() != image:
        output.write_bytes(image)
