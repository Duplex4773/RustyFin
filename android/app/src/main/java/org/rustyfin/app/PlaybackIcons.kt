package org.rustyfin.app

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp

internal object PlaybackIcons {
    val Pause = glyph("Pause", "M6 5H10V19H6Z M14 5H18V19H14Z")
    val Previous = glyph("Previous", "M5 6H7V18H5Z M18 6L9 12L18 18Z")
    val Next = glyph("Next", "M17 6H19V18H17Z M6 6L15 12L6 18Z")
    val BackTen = glyph(
        "Back ten",
        "M12 5V2L7 6L12 10V7A6.5 6.5 0 1 1 5.5 13.5H3.5A8.5 8.5 0 1 0 12 5Z " +
            "M8 12H10V17H8.5V13.5H8Z M11 12H15.5V17H11Z M12.5 13.5V15.5H14V13.5Z",
    )
    val ForwardTen = glyph(
        "Forward ten",
        "M12 5V2L17 6L12 10V7A6.5 6.5 0 1 0 18.5 13.5H20.5A8.5 8.5 0 1 1 12 5Z " +
            "M8 12H10V17H8.5V13.5H8Z M11 12H15.5V17H11Z M12.5 13.5V15.5H14V13.5Z",
    )
    val Audio = glyph("Audio", "M9 4V14.5A3.5 3.5 0 1 0 11 17.5V8H17V4Z")
    val Chapters = glyph("Chapters", "M5 5H19V20L12 16L5 20Z M7 7V16.5L12 13.7L17 16.5V7Z")
    val Captions = glyph(
        "Captions",
        "M2 5H22V19H2Z M4 7V17H20V7Z " +
            "M6 9H11V10.5H7.5V13.5H11V15H6Z M13 9H18V10.5H14.5V13.5H18V15H13Z",
    )

    private fun glyph(name: String, path: String): ImageVector =
        ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
            .addPath(
                pathData = PathParser().parsePathString(path).toNodes(),
                pathFillType = PathFillType.EvenOdd,
                fill = SolidColor(Color.Black),
            )
            .build()
}
