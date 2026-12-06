"""Regression controls for the Pixel HDR presentation probe. Run with unittest discovery."""
import unittest

from hdr10plus_probe import pixel_hdr_active, pixel_hdr_output


PACKAGE = "org.rustyfin.app"
SURFACE = """
Display 17 (physical, "internal")
   layerFilter={layerStack=0 toInternalDisplay=true skipScreenshot=false }
  - Output Layer 0x1(SurfaceView[org.rustyfin.app/Main](BLAST)#7)
    Region output visibleRegion (count=1)
      [0, 12, 1000, 760]
    forceClientComposition=false clearClientTarget=false displayFrame=[0 12 1000 760] sourceCrop=[0 0 640 360] dataspace=BT2020_ITU_PQ (298188800)
    hwc: layer=0x2 composition=DEVICE (2)
==== Mini dump ====
|0|3|EXYNOS_YCbCr_P010_SPN|BT2020,ST2084,Limited|0|None|1|ROT_90|0,0,640,360|0,12,1000,760|DEV, DEV, DEV||DPP|
[PrimaryDisplay] display information size: 1000 x 2000
"""
DISPLAY = """
Display Power Controller:
  mDisplayId=0
Display Power Controller Locked State:
HighBrightnessModeState:
  mHbmMode=hdr
  mIsHdrLayerPresent=true
Brightness Events:
  hdrSdrRatio 8.0
"""


class PixelHdrOutputTest(unittest.TestCase):
    def test_active_internal_scanout(self):
        for newline in ("\n", "\r\n"):
            with self.subTest(newline=newline):
                self.assertTrue(pixel_hdr_active(pixel_hdr_output(
                    SURFACE.replace("\n", newline), DISPLAY.replace("\n", newline), PACKAGE)))

    def test_hlg_requires_matching_source_and_scanout(self):
        hlg = SURFACE.replace("_PQ", "_HLG").replace("ST2084", "HLG")
        output = pixel_hdr_output(hlg, DISPLAY, PACKAGE)
        self.assertTrue(pixel_hdr_active(output, "hlg"))
        self.assertFalse(pixel_hdr_active(output))
        self.assertFalse(pixel_hdr_active(pixel_hdr_output(
            hlg.replace("_HLG", "_PQ"), DISPLAY, PACKAGE), "hlg"))

    def test_unrelated_or_invisible_plane(self):
        for original, replacement in [
            (PACKAGE, "com.example.other"),
            ("toInternalDisplay=true", "toInternalDisplay=false"),
            ("[PrimaryDisplay]", "[ExternalDisplay]"),
            ("[0, 12, 1000, 760]", "[0, 0, 0, 0]"),
            ("dataspace=BT2020_ITU_PQ", "dataspace=V0_SRGB"),
            ("composition=DEVICE", "composition=CLIENT"),
            ("|0,12,1000,760|", "|0,0,1000,760|"),
            ("DEV, DEV, DEV", "DEV, CLIENT, CLIENT"),
        ]:
            with self.subTest(replacement=replacement):
                self.assertFalse(pixel_hdr_active(pixel_hdr_output(
                    SURFACE.replace(original, replacement), DISPLAY, PACKAGE)))

    def test_stale_metrics_and_other_displays(self):
        for display in ("hdrSdrRatio 8.0", DISPLAY.replace("mHbmMode=hdr", "mHbmMode=off"),
                        DISPLAY.replace("Present=true", "Present=false"),
                        DISPLAY.replace("Present=true", "Present=false") + DISPLAY.replace("mDisplayId=0", "mDisplayId=1")):
            with self.subTest(display=display):
                self.assertFalse(pixel_hdr_active(pixel_hdr_output(SURFACE, display, PACKAGE)))
