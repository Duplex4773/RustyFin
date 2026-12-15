# Waterline

`waterline.svg` is the master for the RustyFin logo. The orange fin (`#ff703d`) and turquoise wave (`#3ac9b5`) are separated by a transparent gap. The lettering is outlined, so the logo renders independently of installed fonts.

The desktop app renders the 4∶1 wordmark directly at the current display scale. Keep the following exports in sync for the README, Android build, Windows resource compiler and Inno Setup.

| File | Export |
| --- | --- |
| `waterline.png` | Full wordmark at 1440 × 360 with ivory `#fff4e4` lettering |
| `waterline-on-light.png` | Same lockup with `#11151c` lettering |
| `waterline.ico` | Transparent mark at 16, 20, 24, 32, 40, 48, 64, 96, 128 and 256 px |
| `android/app/src/main/res/drawable-nodpi/rustyfin_mark.png` | Same 256 px mark as the largest ICO frame |

For the square mark, hide the `wordmark` group and use `width="450" height="450" viewBox="59 35 450 450"`. Export each size from the vector with transparent padding. The checked-in exports use resvg 0.49, averaging premultiplied samples at 12× through 64 px and 4× for larger sizes. Android adds its adaptive icon inset separately.
