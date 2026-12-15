package org.rustyfin.app

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.graphics.Color

// Mirror the desktop chrome and player colours in ui/theme.rs and ui/screens/player_chrome.rs.
internal val Canvas = Color(0xFF0B0D12)
internal val Panel = Color(0xFF13161F)
internal val Raised = Color(0xFF1D202B)
internal val Selected = Color(0xFF303646)
internal val PrimaryText = Color.White
internal val Secondary = Color(0xFFC4CEDC)
internal val Muted = Color(0xFF8895AA)
private val Metadata = Color(0xFF94A3B8)
internal val Available = Color(0xFF34D399)
internal val Warning = Color(0xFFFBBF24)
private val RestEdge = Selected

// Variable font resources are local so the offline library uses the same type as Discover.
@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
private fun family(resource: Int) = FontFamily(
    *listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map { weight ->
        Font(resource, weight, variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight)))
    }.toTypedArray()
)
private val manrope = family(R.font.manrope)
private fun type(size: Int, line: Int, weight: FontWeight = FontWeight.Normal) =
    TextStyle(fontFamily = manrope, fontSize = size.sp, lineHeight = line.sp, fontWeight = weight)
internal val CinemaType = Typography(
    displayLarge = type(36, 42, FontWeight.Bold),
    displayMedium = type(32, 38, FontWeight.Bold),
    displaySmall = type(30, 36, FontWeight.Bold),
    headlineLarge = type(28, 34, FontWeight.Bold),
    headlineMedium = type(24, 30, FontWeight.Bold),
    headlineSmall = type(20, 26, FontWeight.Bold),
    titleLarge = type(18, 24, FontWeight.Bold),
    titleMedium = type(16, 22, FontWeight.Bold),
    titleSmall = type(14, 20, FontWeight.Bold),
    bodyLarge = type(16, 24), bodyMedium = type(14, 21), bodySmall = type(12, 18),
    labelLarge = type(14, 20, FontWeight.SemiBold),
    labelMedium = type(12, 16, FontWeight.Medium), labelSmall = type(11, 14, FontWeight.Medium),
)
internal val CinemaShapes = Shapes(extraSmall = RoundedCornerShape(4.dp), small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(12.dp), large = RoundedCornerShape(12.dp), extraLarge = RoundedCornerShape(16.dp))

@Composable
internal fun posterColumns(preferred: org.rustyfin.bridge.GridSize?): Int = posterColumns(when (preferred) {
    org.rustyfin.bridge.GridSize.SMALL -> 4
    org.rustyfin.bridge.GridSize.LARGE -> 2
    else -> 3
})

@Composable
internal fun posterColumns(preferred: Int): Int {
    val scale = LocalDensity.current.fontScale.coerceAtLeast(1f)
    val width = LocalConfiguration.current.screenWidthDp - 32
    return (width / (100 * scale + 8)).toInt().coerceIn(1, preferred)
}

internal val RustyFinColorScheme = darkColorScheme(
    primary = PrimaryText,
    onPrimary = Canvas,
    primaryContainer = Selected,
    onPrimaryContainer = PrimaryText,
    inversePrimary = Canvas,
    secondary = Secondary,
    onSecondary = Canvas,
    secondaryContainer = Selected,
    onSecondaryContainer = PrimaryText,
    tertiary = Metadata,
    onTertiary = Canvas,
    tertiaryContainer = Raised,
    onTertiaryContainer = PrimaryText,
    error = Color(0xFFFF5449),
    onError = Canvas,
    background = Canvas,
    onBackground = PrimaryText,
    surface = Panel,
    onSurface = PrimaryText,
    surfaceVariant = Raised,
    onSurfaceVariant = Secondary,
    surfaceTint = Color.Transparent,
    inverseSurface = PrimaryText,
    inverseOnSurface = Canvas,
    outline = Muted,
    outlineVariant = RestEdge,
    surfaceDim = Canvas,
    surfaceBright = Selected,
    surfaceContainerLowest = Canvas,
    surfaceContainerLow = Panel,
    surfaceContainer = Raised,
    surfaceContainerHigh = Raised,
    surfaceContainerHighest = Selected,
)

internal object PlayerColors {
    val edge = Color(0x30FFFFFF)
    val clock = Color(0x52080A10)
    val title = Color(0xAB0C0E13)
    val notice = Color(0xB80C0E13)
    val drawer = Color(0xD40C0E13)
    val rail = Color(0x32FFFFFF)
    val buffered = Color(0x48FFFFFF)
    val chapterEdge = Color(0xDA090A0F)
    val focus = Color(0xFFF2F6FF)
}
