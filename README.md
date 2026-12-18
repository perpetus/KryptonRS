# KryptonRS

Krypton's browser UI in Rust, drawn with [Longbridge's gpui-fast](https://github.com/longbridge/gpui-fast).

KryptonRS is experimental. It replaces the current C++ UI only if it measures faster.

## Layout

| Path | Contents |
|---|---|
| `crates/kr_core` | Behaviour and state, with no UI toolkit |
| `crates/kr_ui` | Theme and reusable elements |
| `crates/kr_i18n` | Translatable text |
| `crates/kr_shell` | The UI, drawn with GPUI |
| `crates/kr_platform_win` | Windows-only system integration: colours, high contrast, animation settings |
| `crates/kr_preview` | A standalone window fed by a fake browser |
| `crates/kr_gpui_patches` | Reads the GPUI patch series and whether it is applied |
| `assets/i18n` | UI text, one Fluent file per area and locale |
| `third_party/gpui` | Longbridge's gpui-fast, pinned as a git submodule under Apache-2.0 |
| `patches/gpui` | KryptonRS patches applied on top of gpui-fast |
| `xtask` | Repository tasks |

## Building

```sh
git submodule update --init
cargo xtask gpui apply
cargo run -p kr_preview
```

`cargo xtask gpui check` shows whether the GPUI patches are applied.

## License

GPL-3.0. See [LICENSE](LICENSE).
