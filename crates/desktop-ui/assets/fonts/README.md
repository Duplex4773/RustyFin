# Desktop fonts

Both GPUI backends register these embedded faces before opening the window. Keep the font families in the shared theme in sync with their internal names.

- Manrope Regular, Medium, SemiBold and Bold are the unmodified static TrueType faces from Google Fonts (gstatic Manrope v23). The [Manrope OFL notice](https://github.com/google/fonts/blob/b31870aff700ab7a1d74fa0c6887d95beb9e0037/ofl/manrope/OFL.txt) accompanies them.
- RustyFin Desktop Icons contains the 58 Microsoft Fluent System Icons used by the desktop UI. The outlines come from the regular and filled font files at [revision a3de632](https://github.com/microsoft/fluentui-system-icons/tree/a3de63245b4fa49c30e20d9838593a105affe774/fonts). The MIT license accompanies them. `glyphs.txt` maps the app's code points to the upstream glyph names. The subset uses a 1024-unit square advance. Center each icon's outline in that square and set its left side bearing to the translated outline's `xMin` so DirectWrite and FreeType place it consistently.

Keep the RustyFin-drawn lowercase `m` when regenerating the icon font. GPUI's Linux text backend uses it to qualify the face for primary font selection. The Linux regression uses a [synthetic competing font](../../tests/fixtures/colliding-icons.ttf) whose diamond maps to the same 58 private-use code points.

Distribute both license notices with desktop binaries.
