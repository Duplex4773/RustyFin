package org.rustyfin.app

import androidx.compose.material3.darkColorScheme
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
private val RestEdge = Color(0x1AFFFFFF)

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
    val dock = Color(0x870C0E13)
    val dockTop = dock.copy(alpha = dock.alpha * 0.74f)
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
