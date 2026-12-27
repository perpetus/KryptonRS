#!/usr/bin/env python3
"""Build the symbol font used where Windows' own icon font isn't installed.

The interface, the Space icons and the container icons are stored as Windows
symbol code points. `design/symbol-font.json` pairs them with drawings of the
pinned Fluent System Icons pack, and this script turns those into a font.

    python tools/gen_symbol_font.py <svg-icons-1.1.344.tgz>

The archive's address and checksum are in `assets/icons/packs/manifest.json`.
Needs fontTools.
"""

import base64
import hashlib
import io
import json
from pathlib import Path
import re
import sys
import tarfile
from xml.etree import ElementTree

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path

FAMILY = "Krypton Symbols"
UNITS_PER_EM = 2048
VIEW_BOX = 20
# Seconds from 1904 to the pack's release, so that a rebuild changes nothing.
TIMESTAMP = 3_840_000_000


def read_pack(root: Path, archive: Path) -> tarfile.TarFile:
    manifest = json.loads((root / "assets/icons/packs/manifest.json").read_bytes())
    pack = next(entry for entry in manifest["packs"] if entry["id"] == "fluent")
    data = archive.read_bytes()
    digest = base64.b64encode(hashlib.sha512(data).digest()).decode()
    if pack["integrity"] != f"sha512-{digest}":
        raise ValueError(f"{archive} isn't the pinned {pack['package']} {pack['version']}")
    return tarfile.open(fileobj=io.BytesIO(data))


def drawing(svg: bytes, scale: float):
    """The outline of a 20 x 20 icon, centred in the em square."""
    pen = TTGlyphPen(None)
    unit = UNITS_PER_EM / VIEW_BOX * scale
    edge = UNITS_PER_EM * (1 - scale) / 2
    # SVG runs down and a font runs up, which also turns the outlines around.
    to_em = TransformPen(
        Cu2QuPen(pen, max_err=1.0, reverse_direction=False),
        (unit, 0, 0, -unit, edge, UNITS_PER_EM - edge),
    )
    for element in ElementTree.fromstring(svg).iter():
        name = element.tag.rpartition("}")[2]
        if name == "path":
            # A subpath may go on from where the last one closed.
            path = re.sub(r"([zZ])\s*(?=[^mMzZ\s])", r"\1m0 0", element.attrib["d"])
            parse_path(re.sub(r"([zZ])\s*[zZ]+", r"\1", path), to_em)
        elif name not in {"svg", "g", "title"}:
            raise ValueError(f"can't draw <{name}>")
    return pen.glyph()


def main() -> None:
    root = Path(__file__).resolve().parents[1]
    pack = read_pack(root, Path(sys.argv[1]))
    table = json.loads((root / "design/symbol-font.json").read_text(encoding="utf-8"))
    symbols = {int(code, 16): name for code, name in table["symbols"].items()}

    # A Space or a container may hold a symbol that has no drawing here.
    catalog = json.loads((root / "design/symbols.json").read_text(encoding="utf-8"))
    others = {ord(symbol["value"]) for symbol in catalog if symbol["icon"]} - set(symbols)

    empty = TTGlyphPen(None).glyph()
    glyphs = {".notdef": empty, "space": empty}
    # Text systems turn down a font that has no "m".
    characters = {ord(" "): "space", ord("m"): "space"}
    offered = []
    for code, name in [*sorted(symbols.items()), *((code, table["other"]) for code in sorted(others))]:
        icon, _, style = name.partition("@")
        glyph = f"{icon}.{style}" if style else icon
        characters[code] = glyph
        if glyph in glyphs:
            continue
        source = f"package/icons/{icon}_20_{style or 'regular'}.svg"
        glyphs[glyph] = drawing(pack.extractfile(source).read(), table["scale"])
        offered.append(code)

    font = FontBuilder(UNITS_PER_EM, isTTF=True)
    font.setupGlyphOrder(list(glyphs))
    font.setupCharacterMap(characters)
    font.setupGlyf(glyphs)
    left = {name: getattr(glyph, "xMin", 0) for name, glyph in glyphs.items()}
    font.setupHorizontalMetrics({name: (UNITS_PER_EM, left[name]) for name in glyphs})
    font.setupHorizontalHeader(ascent=UNITS_PER_EM, descent=0)
    font.setupNameTable(
        {
            "familyName": FAMILY,
            "styleName": "Regular",
            "uniqueFontIdentifier": FAMILY,
            "fullName": FAMILY,
            "psName": FAMILY.replace(" ", ""),
            "version": "Version 1.000",
            "copyright": "Copyright (c) 2020 Microsoft Corporation",
            "licenseDescription": "MIT License",
        }
    )
    font.setupOS2(
        sTypoAscender=UNITS_PER_EM,
        sTypoDescender=0,
        sTypoLineGap=0,
        usWinAscent=UNITS_PER_EM,
        usWinDescent=0,
    )
    font.setupPost(keepGlyphNames=False)
    font.updateHead(created=TIMESTAMP, modified=TIMESTAMP)
    font.font.recalcTimestamp = False
    buffer = io.BytesIO()
    font.save(buffer)

    target = root / "crates/kr_ui/assets/krypton-symbols.ttf"
    write(target, buffer.getvalue())
    print(f"{FAMILY}: {len(symbols)} symbols, {len(offered)} drawings, {target.stat().st_size} bytes")
    write_table(root, offered)


def write_table(root: Path, offered: list[int]) -> None:
    lines = [
        "// Generated by tools/gen_symbol_font.py from design/symbol-font.json.",
        "",
        "/// The first symbol of each drawing, in code point order.",
        "#[rustfmt::skip]",
        "pub(super) const OFFERED: &[char] = &[",
        *rows(offered),
        "];",
        "",
    ]
    write(root / "crates/kr_ui/src/symbol_font/table.rs", "\n".join(lines).encode())


def rows(codes: list[int]) -> list[str]:
    cells = [f"'\\u{{{code:X}}}'," for code in codes]
    return ["    " + " ".join(cells[at : at + 8]) for at in range(0, len(cells), 8)]


def write(target: Path, data: bytes) -> None:
    if not target.exists() or target.read_bytes() != data:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)


if __name__ == "__main__":
    main()
