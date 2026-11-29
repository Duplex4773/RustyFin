# Desktop fonts

Both GPUI backends register these embedded faces before opening the window. Keep the font families in the shared theme in sync with their internal names.

- The regular, semibold and bold Selawik faces are the original TrueType files from [Microsoft's Selawik 1.01 release](https://github.com/microsoft/Selawik/releases/tag/1.01). The SIL Open Font License accompanies them.
- RustyFin Desktop Icons contains the 58 Microsoft Fluent System Icons used by the desktop UI. The outlines come from the regular and filled font files at [revision a3de632](https://github.com/microsoft/fluentui-system-icons/tree/a3de63245b4fa49c30e20d9838593a105affe774/fonts). The MIT license accompanies them. `glyphs.txt` maps the app's existing code points to the exact upstream glyph names. The subset uses a 1024-unit em and retains the source glyph metrics at that scale.

Distribute both license notices with desktop binaries.
