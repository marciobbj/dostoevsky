# gpui-pre-windows 0.3.9, patched

A copy of [`gpui-pre-windows` 0.3.9](https://crates.io/crates/gpui-pre-windows) (Apache-2.0,
`LICENSE-APACHE`), used through `[patch.crates-io]` in the workspace `Cargo.toml`. It is the
crate as published with DirectWrite's glyph runs placed where DirectWrite puts them, because
as published Hebrew and Arabic come out mirrored on Windows (dsky-fbso.11), and with shortcut keys
named by the US layout's keys, because as published Ctrl+, in a Russian layout is `ctrl-б` and matches nothing.
Each change is marked `dostoevsky patch` in `src/direct_write.rs` and `src/keyboard.rs`.

| Was | Now | What changes |
|---|---|---|
| `DrawGlyphRun` places each run's glyphs after the previous run's, left to right in string order, and ignores `baselineOriginX` and the bidi level | glyphs start at `baselineOriginX`; in a right-to-left run (odd bidi level) they go leftwards from it, then are stored left to right | Hebrew and Arabic read right to left, and a right-to-left stretch's words are in the right order. The layout holds them as CoreText's does on the Mac (left to right, string indices falling within a right-to-left run), so the caret, selection and clicks behave as there. |
| the line's width is the sum of the advances | the right end of the rightmost run | The same for left-to-right text. |
| `LineLayout::runs` in the order DirectWrite drew them | sorted left to right | Code that walks glyphs by x (`x_for_index`, `closest_index_for_x`) sees them in order. |
| `StringIndexConverter::advance_to_utf16_ix` only moves forward | starts over for an earlier index | A run drawn before an earlier one in the string still gets its own string indices. |
| `get_keystroke_key` names a key by the current layout's character (`MapVirtualKeyW`) | with Ctrl, Alt or Win held, a key whose character there isn't ASCII is named by the US layout's key in its place (`us_keystroke_key`) | Shortcuts work in Russian, Greek, Hebrew and other non-Latin layouts, as on the Mac. Latin layouts (AZERTY, QWERTZ) keep their own letters; text typed without those modifiers is unchanged. |

`direct_write::tests::right_to_left_text_reads_right_to_left` checks the first four,
`keyboard::tests::us_keys_name_keys_in_any_layout` the last:
`cargo test -p gpui-pre-windows -- right_to_left us_keys` (the crate isn't a workspace member, so
`cargo test --workspace` doesn't run it). The crate's own `keyboard::tests::test_keyboard_mapper`
fails when the current keyboard layout isn't US English; that's upstream's, not this patch's.

## Upgrading GPUI

When `gpui-kit` moves to a newer `gpui-pre`, bring its `gpui-pre-windows` source into a folder
under `target/`, apply the changes above to this folder (keep this file), bump the version in
its `Cargo.toml`, and run the test above. If upstream places right-to-left runs itself, remove
the folder and the `[patch.crates-io]` entry instead.
