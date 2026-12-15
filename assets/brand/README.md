# Play Fin

`play-fin.svg` is the master. The desktop app renders the 4∶1 lockup directly at the current display scale. The lettering is outlined and the play aperture is transparent.

Keep the existing export names for the README, Android build, Windows resource compiler and Inno Setup.

| File | Export |
| --- | --- |
| `waterline.png` | Full lockup at 1440 × 360 with white lettering |
| `waterline-on-light.png` | Same lockup with `#11151c` lettering |
| `waterline.ico` | Transparent mark at 16, 20, 24, 32, 40, 48, 64, 96, 128 and 256 px |
| `android/app/src/main/res/drawable-nodpi/rustyfin_mark.png` | Same 256 px mark as the largest ICO frame |

For the square mark, hide the `wordmark` group and use `viewBox="122 96 366 366"`. Export each size from the vector with transparent padding. The checked-in exports use resvg 0.49, averaging premultiplied samples at 12× through 64 px and 4× for larger sizes. Android adds its adaptive icon inset separately.
