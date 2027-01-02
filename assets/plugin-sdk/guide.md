# Krypton plugin drafting guide

Required manifest keys: `manifestVersion: 1`, reverse-domain `id`, `name`, `version`, `description`. Add `permissions` and `contributes`. The user approves a draft and can undo a 15-second trial. No scripts.

Limits: 65536 manifest bytes, 24 JSON levels, 96 total nodes, eight view levels, eight PNGs of at most 131072 bytes and 256 × 256 pixels. Maximum 16 entries per list and priority −100 to 100.

## Slots

- `sidebar.header` (before, after) — Small panels above the tab list.
- `sidebar.footer` (before, after) — Space counters and quick actions.
- `toolbar.leading` (before, after) — Leading quick actions.
- `toolbar.trailing` (before, after) — Trailing quick actions.
- `start_page.below_bar` (before, after, wrap, replace) — Small panels below the resting bar.
- `command_bar.results` (before, after) — Extra rows in non-chat results.
- `menu.app` (before, after) — App menu actions.
- `menu.tab` (before, after) — Actions for the menu tab.
- `menu.space` (before, after) — Actions for the menu Space.
- `settings.nav` (after) — Extra controls below the built-in sections.

Nodes: row, column, text, icon, image, button, toggle, spacer, divider, tooltip, original. A wrap contains exactly one `original`; other modes contain none. Text uses `label` or `bind: space.tab_count`. Images use a referenced PNG filename. Row/column use `children`; buttons/toggles use `label` and `run`; tooltip uses `label` and `child`. Style has gap/radius (small/medium/large) and color/background (text/muted/accent/surface).

## Actions and rules

- `tabs.new`.
- `tabs.activate` with optional target: active (default) or menu.
- `tabs.close` with optional target: active (default) or menu.
- `tabs.sleep` with optional target: active (default) or menu.
- `navigation.back`.
- `navigation.forward`.
- `navigation.reload`.
- `spaces.select` with optional target: active (default) or menu.
- `library.toggle`.

Declare `ui.slots` for panels, `ui.override` for wrap/replace, `tabs.read` for the count or pinned condition, `commands.run` for action lists, `events.observe` for finished/store triggers, and `hook:<command>` for each before trigger. Use one trigger (`before`, `finished`, `event`) and one effect (`run`, or for before rules `change` / `decision: cancel`). Store events: tabs.changed, tabs.active_changed, spaces.changed, layout.changed, library.changed. Optional `condition: pinned_without_shift` is for before rules with tab targets. Shortcuts reference names from `contributes.commands` and use ctrl-alt or ctrl-shift-alt plus a letter or digit. Ctrl+Alt+Shift+R is reserved.

## Examples

`{"before":"tabs.close","condition":"pinned_without_shift","decision":"cancel"}`

`{"slot":"toolbar.trailing","mode":"before","view":{"type":"button","label":"New tab","run":[{"command":"tabs.new"}]}}`
