package org.rustyfin.app

import android.graphics.Bitmap
import android.provider.Settings
import androidx.compose.animation.core.*
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import org.rustyfin.bridge.*
import java.util.Locale

@Composable
internal fun motionAllowed(model: PhoneModel): Boolean {
    val resolver = LocalContext.current.contentResolver
    val active = model.inForeground && model.destinations.settings?.reduceMotion == false
    if (!active) return false
    val enabled by produceState(android.animation.ValueAnimator.areAnimatorsEnabled(), resolver) {
        val observer = object : android.database.ContentObserver(android.os.Handler(android.os.Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                value = Settings.Global.getFloat(resolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) > 0f
            }
        }
        resolver.registerContentObserver(Settings.Global.getUriFor(Settings.Global.ANIMATOR_DURATION_SCALE), false, observer)
        observer.onChange(false)
        awaitDispose { resolver.unregisterContentObserver(observer) }
    }
    return enabled
}

private val LightLevel.amount get() = when (this) {
    LightLevel.OFF -> 0f
    LightLevel.SUBTLE -> .28f
    LightLevel.VIVID -> .60f
    LightLevel.BOLD -> 1f
}

@Composable
internal fun rememberArt(model: PhoneModel, title: Title?, wide: Boolean, local: Boolean, logo: Boolean = false): Bitmap? {
    if (title == null) return null
    return key(title.key, wide, local, logo, model.artworkRevision) {
        produceState<Bitmap?>(null) { value = model.poster(title, wide, local, logo) }.value
    }
}

@Composable
internal fun rememberPalette(model: PhoneModel, image: Bitmap?): DetailsPalette? = key(image) {
    produceState<DetailsPalette?>(null) {
        if (image != null) value = model.artworkPalette(image, Secondary.toArgb())
    }.value
}

@Composable
internal fun CinemaBackdrop(
    image: Bitmap?, palette: DetailsPalette?, prefs: PhoneSettings?, modifier: Modifier,
    motion: Boolean, style: BackgroundStyle = prefs?.background ?: BackgroundStyle.OLED_BLACK,
    compareOff: Boolean = false,
) {
    val light = if (compareOff) 0f else prefs?.adaptiveLight?.amount ?: 0f
    val live = if (compareOff || !motion || image == null) 0f else prefs?.liveBackdrops?.amount ?: 0f
    val hue = palette?.let { Color(it.surfaceArgb.toInt()) } ?: Selected
    val second = palette?.let { Color(it.accentArgb.toInt()) } ?: Muted
    Box(modifier.clipToBounds().background(Color.Black)) {
        if (image != null) {
            // Transform the decoded bitmap on the render layer. No frame decoding or
            // timer is scheduled for an inactive page, a static preview or reduced motion.
            val phase = if (live > 0f) rememberInfiniteTransition(label = "Artwork drift")
                .animateFloat(0f, 1f, infiniteRepeatable(tween(12500, easing = FastOutSlowInEasing),
                    RepeatMode.Reverse), label = "Pan") else null
            Image(image.asImageBitmap(), null, Modifier.matchParentSize().graphicsLayer {
                val p = phase?.value ?: 0f
                scaleX = 1f + live * (.05f + p * .05f)
                scaleY = scaleX
                translationX = (p - .5f) * live * size.width * .04f
            }, contentScale = ContentScale.Crop)
        }
        val wash = when (style) {
            BackgroundStyle.OLED_BLACK -> Brush.verticalGradient(.2f to Color.Transparent, 1f to Color.Black)
            BackgroundStyle.ARTWORK_HALO -> Brush.radialGradient(listOf(Color.Transparent, hue.copy(alpha = .6f), Color.Black))
            BackgroundStyle.ARTWORK_WASH -> Brush.linearGradient(listOf(hue.copy(alpha = .76f), second.copy(alpha = .32f)))
        }
        Box(Modifier.matchParentSize().background(wash))
        if (light > 0f) Box(Modifier.matchParentSize().background(Brush.horizontalGradient(
            listOf(second.copy(alpha = light * .48f), Color.Transparent, hue.copy(alpha = light * .55f)))))
        Box(Modifier.matchParentSize().background(Brush.verticalGradient(
            0f to Color.Black.copy(alpha = .54f), .27f to Color.Transparent,
            .62f to Color.Black.copy(alpha = .35f), 1f to Color.Black.copy(alpha = .91f))))
    }
}

@Composable
internal fun AppearanceSettings(model: PhoneModel, prefs: PhoneSettings) {
    val state = model.destinations
    val enabled = !state.settingsBusy
    val source = remember(state.discover?.featured, model.titles, model.savedDownloads) {
        state.discover?.featured?.firstOrNull { it.title.hasBackdrop }?.title
            ?: model.titles.firstOrNull { it.hasBackdrop || it.hasArtwork }
            ?: model.savedDownloads.firstOrNull { it.ready }?.title
    }
    val image = rememberArt(model, source, true, model.libraryOffline)
    val palette = rememberPalette(model, image)
    val motion = motionAllowed(model)
    var off by remember { mutableStateOf(false) }
    val styles = mapOf(BackgroundStyle.OLED_BLACK to "OLED Black", BackgroundStyle.ARTWORK_HALO to "Artwork Halo",
        BackgroundStyle.ARTWORK_WASH to "Artwork Wash")
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text("Featured background", style = MaterialTheme.typography.titleLarge)
        val large = LocalDensity.current.fontScale > 1.3f
        FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            styles.forEach { (style, label) ->
                val chosen = prefs.background == style
                Surface(onClick = { state.save(SettingsChange.Background(style)) }, enabled = enabled,
                    modifier = Modifier.then(if (large) Modifier.fillMaxWidth() else Modifier.weight(1f))
                        .semantics { selected = chosen }, shape = MaterialTheme.shapes.small,
                    border = androidx.compose.foundation.BorderStroke(1.dp, if (chosen) PrimaryText else Selected)) {
                    Column {
                        CinemaBackdrop(image, palette, prefs, Modifier.fillMaxWidth().height(54.dp), false, style, true)
                        Text(label, Modifier.padding(8.dp), style = MaterialTheme.typography.labelMedium)
                    }
                }
            }
        }
        Box(Modifier.fillMaxWidth().heightIn(min = if (large) 220.dp else 116.dp).clip(MaterialTheme.shapes.medium)) {
            CinemaBackdrop(image, palette, prefs, Modifier.matchParentSize(), motion, compareOff = off)
            Text(if (off) "Effects off" else styles.getValue(prefs.background),
                Modifier.align(Alignment.BottomStart).padding(12.dp), style = MaterialTheme.typography.titleMedium)
            FilledTonalButton(onClick = { off = !off }, modifier = Modifier.align(Alignment.TopEnd).padding(4.dp)) {
                Text(if (off) "Show settings" else "Compare with Off")
            }
        }
        for (adaptive in listOf(true, false)) {
            val name = if (adaptive) "Adaptive light" else "Live backdrops"
            Text(name, style = MaterialTheme.typography.titleMedium)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (level in LightLevel.entries) {
                    val label = level.name.lowercase().replaceFirstChar { it.uppercase() }
                    FilterChip(selected = level == if (adaptive) prefs.adaptiveLight else prefs.liveBackdrops,
                        enabled = enabled, modifier = Modifier.semantics { contentDescription = "$name $label" },
                        onClick = {
                            off = false
                            state.save(if (adaptive) SettingsChange.AdaptiveLight(level) else SettingsChange.LiveBackdrops(level))
                        }, label = { Text(label) })
                }
            }
        }
        SettingsSwitch("Reduce motion", prefs.reduceMotion, enabled) { state.save(SettingsChange.ReduceMotion(it)) }
        SettingsSwitch("Technical badges", prefs.technicalBadges, enabled) { state.save(SettingsChange.TechnicalBadges(it)) }
        SettingsSwitch("Ratings", prefs.showRatings, enabled) { state.save(SettingsChange.ShowRatings(it)) }
        SettingsSwitch("Title logos", prefs.showLogos, enabled) { state.save(SettingsChange.ShowLogos(it)) }
    }
}

internal fun Title.yearRating(model: PhoneModel) = listOfNotNull(year?.toString(),
    rating?.takeIf { model.destinations.settings?.showRatings != false }?.let { String.format(Locale.ROOT, "★ %.1f", it) })
    .joinToString(" · ").ifBlank { null }

@Composable
internal fun rememberSummary(model: PhoneModel, title: Title, local: Boolean): CardSummary? =
    key(title.key, local, model.artworkRevision) {
        produceState<CardSummary?>(null) { value = model.summary(title, local) }.value
    }

@Composable
internal fun FormatBadge(model: PhoneModel, title: Title, modifier: Modifier = Modifier,
    local: Boolean = model.libraryOffline, saved: SavedDownload? = null, summary: CardSummary? = null) {
    if (model.destinations.settings?.technicalBadges == false) return
    val formats = when {
        saved != null -> saved.format
        local -> model.downloadedCopy(title)?.takeIf { it.title.key == title.key }?.format
        summary != null -> summary.format
        title.kind == "BoxSet" -> null
        title.kind == "Series" || title.kind == "Season" || title.format.fields.isEmpty() ->
            rememberSummary(model, title, false)?.format
        else -> title.format
    } ?: return
    FormatChip(title.name, formats, modifier)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun FormatChip(title: String, formats: VideoFormat, modifier: Modifier) {
    if (formats.fields.isEmpty()) return
    val labels = formats.labels.ifEmpty { listOf("Format") }
    var expanded by remember { mutableStateOf(false) }
    Box(modifier.sizeIn(minHeight = 48.dp, minWidth = 48.dp).clickable(role = Role.Button, onClickLabel = "Show formats for $title") {
        expanded = true
    }.padding(4.dp), contentAlignment = Alignment.TopStart) {
        FlowRow(Modifier.clip(MaterialTheme.shapes.extraSmall).background(Color.Black.copy(alpha = .82f))
            .padding(horizontal = 5.dp, vertical = 3.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            labels.forEach { label ->
                val tint = when (label) {
                    "DV" -> Color(0xFFDCC5FF)
                    "HDR", "HDR10", "HDR10+", "HLG" -> Color(0xFFFFD59A)
                    "SDR" -> Color(0xFFBDE6FB)
                    else -> Color.White
                }
                Text(label, color = tint, style = MaterialTheme.typography.labelSmall)
            }
        }
    }
    if (expanded) ModalBottomSheet(onDismissRequest = { expanded = false }, containerColor = Panel) {
        LazyColumn(contentPadding = PaddingValues(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            item { Text(title, style = MaterialTheme.typography.titleLarge) }
            items(formats.fields) { Text(it) }
            if (formats.groups.isNotEmpty()) item { Text("Episode formats", style = MaterialTheme.typography.titleMedium) }
            items(formats.groups) { Text(it, color = Secondary) }
            item { TextButton(onClick = { expanded = false }) { Text("Close") } }
        }
    }
}

@Composable
internal fun ProgressLine(fraction: Float, modifier: Modifier = Modifier) {
    val value = fraction.coerceIn(0f, 1f)
    Box(modifier.fillMaxWidth().height(4.dp).background(Selected)
        .semantics { progressBarRangeInfo = ProgressBarRangeInfo(value, 0f..1f) }) {
        Box(Modifier.fillMaxHeight().fillMaxWidth(value).background(PrimaryText))
    }
}
