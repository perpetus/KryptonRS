`grain-bg.png` is the theme's hard-light grain texture. It is a third-party
asset under the Mozilla Public License 2.0; see `THIRD_PARTY_NOTICES.md` for its
source and licence.
`tools/gen_theme_grain.py` converts it into premultiplied black/white overlay
pixels at build time, preserving grayscale hard-light blending without an
additional runtime dependency or file access on the UI thread.

`grain-bg.bgra` is that output, checked in: 220 x 220 little-endian 0xAARRGGBB
words (B, G, R, A bytes). The browser paints the window backdrop grain from it.
Regenerate it with `python tools/gen_theme_grain.py` after changing the PNG.
