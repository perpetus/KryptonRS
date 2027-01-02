# Third-Party Notices

KryptonRS's GPL-3.0 license applies to its original code and does not replace
the licenses, copyright notices, or trademark rights of the third-party assets
and libraries listed below.

## Chrome icon packs (`assets/icons/packs/`)

Five pinned SVG icon packs are included alongside their complete license texts,
package integrity metadata in
[assets/icons/packs/manifest.json](assets/icons/packs/manifest.json), and
role/accent mapping tables in `assets/icons/packs/roles/*.json` and
`assets/icons/packs/accents/*.json`:

| Pack | Package & version | License | Local notice | Upstream source |
|---|---|---|---|---|
| Fluent System Icons | `@fluentui/svg-icons` `1.1.344` | MIT | [assets/icons/packs/fluent/LICENSE](assets/icons/packs/fluent/LICENSE) | <https://github.com/microsoft/fluentui-system-icons> |
| Lucide | `lucide-static` `1.61.0` | ISC (with MIT Feather subset) | [assets/icons/packs/lucide/LICENSE](assets/icons/packs/lucide/LICENSE) | <https://github.com/lucide-icons/lucide> |
| Phosphor Icons | `@phosphor-icons/core` `2.1.1` | MIT | [assets/icons/packs/phosphor/LICENSE](assets/icons/packs/phosphor/LICENSE) | <https://github.com/phosphor-icons/core> |
| Tabler Icons | `@tabler/icons` `3.49.0` | MIT | [assets/icons/packs/tabler/LICENSE](assets/icons/packs/tabler/LICENSE) | <https://github.com/tabler/tabler-icons> |
| Radix Icons | `@radix-ui/react-icons` `1.3.2` | MIT | [assets/icons/packs/radix/LICENSE](assets/icons/packs/radix/LICENSE) | <https://github.com/radix-ui/icons> |

`crates/kr_ui/assets/krypton-symbols.ttf`, the symbol font of systems other than
Windows, is made of drawings from the same Fluent System Icons package by
`tools/gen_symbol_font.py`, under the same MIT license.

## Chrome SVGs, Library sprite strips, and theme grain (`assets/icons/`, `assets/textures/`)

The standalone SVGs in `assets/icons/*.svg` (except `globe.svg`, noted below,
and Krypton's own `window-*.svg`),
the animated Library sprite strips in `assets/icons/library/*.svg`, and the
hard-light grain texture in
[assets/textures/grain-bg.png](assets/textures/grain-bg.png)
([assets/textures/README.md](assets/textures/README.md)) include assets adapted
from Zen Browser and its contributors under the **Mozilla Public License 2.0**.
Covered SVG files retain their MPL-2.0 headers. A complete copy of the license
is included in [licenses/MPL-2.0.txt](licenses/MPL-2.0.txt).

- Source: <https://github.com/zen-browser/desktop>
- License: MPL-2.0 (<https://mozilla.org/MPL/2.0/>)

[assets/icons/globe.svg](assets/icons/globe.svg) is converted from Chromium's
`chrome/app/vector_icons/globe.icon` under Chromium's **BSD-style license**
(`Copyright 2026 The Chromium Authors`; notice retained in the file).

- Source: <https://www.chromium.org/>

## Krypton app icon variants (`assets/browser-icons/`)

The ten colour variants in `assets/browser-icons/*.png` are Krypton-owned
artwork distributed under KryptonRS's GPL-3.0 license.

## Bundled variable interface fonts (`assets/fonts/`)

Seven pinned variable TrueType fonts are included under the **SIL Open Font
License 1.1**, each paired with its complete `OFL.txt` notice and verified
against its pinned byte size and SHA-256 digest before first use:

| Family | Pinned release / revision | License | Local notice | Upstream source |
|---|---|---|---|---|
| Inter Variable | `v4.1` (`4.001`) | SIL OFL-1.1 | [assets/fonts/inter/OFL.txt](assets/fonts/inter/OFL.txt) | <https://github.com/rsms/inter> |
| Geist | `v1.9.2` (`1.900`) | SIL OFL-1.1 | [assets/fonts/geist/OFL.txt](assets/fonts/geist/OFL.txt) | <https://github.com/vercel/geist-font> |
| IBM Plex Sans Var | `@ibm/plex-sans-variable@0.2.0` (`3.000`) | SIL OFL-1.1 | [assets/fonts/ibm-plex-sans/OFL.txt](assets/fonts/ibm-plex-sans/OFL.txt) | <https://github.com/IBM/plex> |
| Atkinson Hyperlegible Next | `7925f50f649b` (`2.001`) | SIL OFL-1.1 | [assets/fonts/atkinson-hyperlegible-next/OFL.txt](assets/fonts/atkinson-hyperlegible-next/OFL.txt) | <https://github.com/googlefonts/atkinson-hyperlegible-next> |
| Plus Jakarta Sans | `2.7.1` (`2.071`) | SIL OFL-1.1 | [assets/fonts/plus-jakarta-sans/OFL.txt](assets/fonts/plus-jakarta-sans/OFL.txt) | <https://github.com/tokotype/PlusJakartaSans> |
| DM Sans | `4412393b7d2d` (`4.004`) | SIL OFL-1.1 | [assets/fonts/dm-sans/OFL.txt](assets/fonts/dm-sans/OFL.txt) | <https://github.com/googlefonts/dm-fonts> |
| Manrope | `468c0dbe38ef` (`4.505`) | SIL OFL-1.1 | [assets/fonts/manrope/OFL.txt](assets/fonts/manrope/OFL.txt) | <https://github.com/aaronbell/manrope> |

## Workspace symbol & emoji metadata (`design/symbols.json`)

Fluent glyph metadata and Unicode 17.0 emoji catalog metadata in
`design/symbols.json` retain their full **MIT** (Microsoft WinUI Gallery) and
**Unicode License v3** notices in
[design/symbols.NOTICE](design/symbols.NOTICE). Microsoft WinUI and WinUI
Gallery MIT license copies are also preserved in
[licenses/WinUI-MIT.txt](licenses/WinUI-MIT.txt) and
[licenses/WinUI-Gallery-MIT.txt](licenses/WinUI-Gallery-MIT.txt).

## Onboarding, importer, and search-provider artwork (`assets/icons/onboarding/`, `assets/icons/browsers/`, `assets/icons/search_engines/`)

Only the artwork files referenced by
[assets/icons/onboarding.json](assets/icons/onboarding.json) are included.
These marks identify supported import sources, browser channels, and search
providers; they remain the artwork and trademark property of their respective
owners and are not covered by KryptonRS's GPL-3.0 grant.

- **SVGL** (MIT) and **Simple Icons** (CC0-1.0) subset in
  `assets/icons/onboarding/`: full license texts, pinned revisions, and
  per-brand source metadata are preserved in
  `assets/icons/onboarding/licenses/` (`svgl.txt`, `simple-icons.txt`,
  `revisions.txt`, `simple-icons-metadata.json`).
  - Sources: <https://github.com/pheralb/svgl>,
    <https://github.com/simple-icons/simple-icons>
- **Simple Icons** (CC0-1.0) outlines of AI providers in
  `assets/icons/logo-openai.svg` (release 15.22.0), `logo-claude.svg`,
  `logo-gemini.svg` and `logo-cursor.svg` (release 16.41.0).
- **T3 Code** (MIT, Copyright (c) 2026 T3 Tools Inc.) outlines of AI providers
  in `assets/icons/logo-opencode.svg`, `logo-opencode-inside.svg`,
  `logo-copilot.svg`, `logo-fx.svg`, `logo-kiro.svg`, `logo-muse.svg`,
  `logo-pi.svg` and `logo-acp.svg`. `logo-antigravity.svg` is traced from its
  picture of the Antigravity mark.
  - Source: <https://github.com/pingdotgg/t3code>, license text in
    `licenses/T3-Code-MIT.txt`.
  - These logos, and the ones above, say which provider the user chose. They
    remain the trademarks of their owners.
- **Dia icon** (`assets/icons/onboarding/dia.png`): official favicon from
  <https://www.diabrowser.com/favicon-96x96.png>.
- **Browser Logos** subset in `assets/icons/browsers/` and search-provider
  artwork in `assets/icons/search_engines/`: identification-only notice is
  preserved in
  [assets/icons/browsers/NOTICE.md](assets/icons/browsers/NOTICE.md).
  - Source: <https://github.com/alrra/browser-logos>

## Liquid glass (`crates/kr_platform_win/src/glass/`, `crates/kr_ui/src/glass_thumb/`)

The lens, edge light and blur of glass surfaces in
`crates/kr_platform_win/src/glass/shaders/` are ported from
**WinUI.Composition.Hlsl**, Copyright (c) 2026 hoshiizumiya, under the MIT
license. Its text is in
[licenses/WinUI-Composition-Hlsl-MIT.txt](licenses/WinUI-Composition-Hlsl-MIT.txt).

- Source: <https://github.com/Millennium-Science-Technology-R-D-Inst/WinUI.Composition.Hlsl>

The optical model, and how glass switches and sliders look and move, follow
Kube's article
[Liquid Glass in the Browser: Refraction with CSS and SVG](https://kube.io/blog/liquid-glass-css-svg).
Krypton's code for them is its own; none of the article's code is included.

## Interface looks (`crates/kr_ui/src/tokens/looks/`)

The macOS look's component sizes, glass tints, light edges and control fills are
ported from **Liqui Design**, Copyright (c) 2026 Fan Li, under the MIT license.
Its text is in [licenses/Liqui-Design-MIT.txt](licenses/Liqui-Design-MIT.txt).
None of its images, wallpapers or logos are included.

- Source: <https://github.com/leefanv/liqui-design>

The GNOME look's measurements and colours come from the Adwaita Design Kit by the
**GNOME Project**, under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). They were
changed to fit Krypton's controls. No GNOME icons, artwork or fonts are included.

The looks are drawn by Krypton. macOS is a trademark of Apple Inc.; GNOME, KDE
and Plasma belong to their owners. None of them endorses Krypton.

## gpui-fast (`third_party/gpui`)

Longbridge's gpui-fast is a fork of GPUI. KryptonRS includes it as a pinned git
submodule under the Apache-2.0 license. [Source](https://github.com/longbridge/gpui-fast) · [License](third_party/gpui/LICENSE)

- Copyright 2022 - 2025 Zed Industries, Inc.
- Copyright 2026 Longbridge.

## Rust crates

The crates compiled into `ui.dll`, with their versions, sources and license
texts, are listed in [licenses/rust-crates.txt](licenses/rust-crates.txt).
`tools/gen_crate_licenses.py` writes it from `Cargo.lock`.

The `libmimalloc-sys` crate contains Microsoft's mimalloc allocator, which is
compiled in under the MIT license.
[Source](https://github.com/microsoft/mimalloc) · [License](licenses/mimalloc-MIT.txt)
