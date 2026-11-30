package org.rustyfin.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.List
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import org.rustyfin.bridge.PlaybackInfo
import org.rustyfin.bridge.PlaybackOptions
import org.rustyfin.bridge.PlayerShader
import org.rustyfin.bridge.PlayerStatus
import org.rustyfin.bridge.Title
import java.util.Locale
import kotlin.math.roundToInt

private enum class PlayerPane(val title: String) {
    SETTINGS("Playback Settings"),
    SPEED("Playback Speed"),
    ZOOM("Zoom"),
    SHADERS("Shaders"),
    QUALITY("Quality"),
    SLEEP("Sleep Timer"),
    AUDIO_SYNC("Audio Sync"),
    SUBTITLE_SYNC("Subtitle Sync"),
    AUDIO("Audio Tracks"),
    SUBTITLES("Subtitles"),
    CHAPTERS("Chapters"),
    EPISODES("Episodes"),
    VOLUME("Volume"),
}

@Composable
internal fun PlaybackOverlay(model: PhoneModel, title: Title, displayHdr10Plus: Boolean) {
    val status = model.status
    val info = model.playbackInfo
    var controls by rememberSaveable { mutableStateOf(true) }
    var locked by rememberSaveable { mutableStateOf(false) }
    var showUnlock by rememberSaveable { mutableStateOf(false) }
    var pane by rememberSaveable { mutableStateOf<PlayerPane?>(null) }
    var fromSettings by rememberSaveable { mutableStateOf(false) }
    var transportHeight by remember { mutableIntStateOf(0) }

    fun closePane() {
        pane = if (fromSettings) PlayerPane.SETTINGS else null
        fromSettings = false
    }
    fun openPane(next: PlayerPane) {
        if (pane == next) {
            closePane()
            return
        }
        fromSettings = pane == PlayerPane.SETTINGS && next != PlayerPane.SETTINGS
        pane = next
        if (next == PlayerPane.EPISODES) model.loadPlaybackEpisodes()
    }
    fun goBack() {
        when {
            pane != null -> closePane()
            locked -> {
                locked = false
                showUnlock = false
                controls = true
            }
            else -> model.stop()
        }
    }

    BackHandler(enabled = pane != null || locked) { goBack() }
    LaunchedEffect(title.key) {
        if (pane == PlayerPane.EPISODES) model.loadPlaybackEpisodes()
    }

    BoxWithConstraints(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.displayCutout)) {
        val panelWidth = if (maxWidth < 480.dp) (maxWidth - 24.dp).coerceAtLeast(0.dp)
            else (maxWidth * 0.46f).coerceIn(260.dp, 376.dp)
        val density = LocalDensity.current
        val cutoutBottom = WindowInsets.displayCutout.getBottom(density)
        val subtitlePosition = when {
            !controls || locked -> 100.0
            transportHeight == 0 || maxHeight <= 0.dp -> 80.0
            else -> with(density) {
                val height = maxHeight.toPx()
                val chrome = transportHeight + cutoutBottom + 8.dp.toPx()
                (100.0 * (1 - chrome / height)).coerceIn(0.0, 100.0)
            }
        }
        LaunchedEffect(subtitlePosition, title.key) { model.subtitlePosition(subtitlePosition) }
        val showEpisodeSkips = maxWidth >= 520.dp
        val splitControls = maxWidth < 380.dp
        val metrics = status?.metrics?.let { metrics ->
            listOfNotNull(
                metrics.size, metrics.fps?.toDoubleOrNull()?.let { "${metricNumber(it)} fps" },
                metrics.decoder?.let { if (it == "no") "Software decode" else it },
                metrics.dropped?.let { "${it} dropped" },
                metrics.buffer?.toDoubleOrNull()?.let { "${metricNumber(it)} s buffered" },
            ).joinToString(" · ")
        }
        val pictureAction = if (locked || !controls) {
            Modifier.clickable(
                interactionSource = null, indication = null, role = Role.Button,
                onClick = { if (locked) showUnlock = !showUnlock else controls = true },
            ).semantics {
                contentDescription = when {
                    !locked -> "Show controls"
                    showUnlock -> "Hide unlock button"
                    else -> "Show unlock button"
                }
            }
        } else {
            Modifier.pointerInput(pane) {
                detectTapGestures { if (pane != null) closePane() else controls = false }
            }
        }
        Box(
            Modifier.fillMaxSize().background(Color.Black.copy(alpha = if (pane == null) 0f else 0.26f))
                .then(pictureAction),
        )

        if (status?.playing != true && !locked) {
            CircularProgressIndicator(Modifier.align(Alignment.Center))
        }
        if (locked && showUnlock) {
            FilledTonalButton(
                onClick = { goBack() },
                modifier = Modifier.align(Alignment.BottomEnd).padding(20.dp),
            ) { Text("Unlock controls") }
        }
        if (controls && !locked) {
            Row(
                Modifier.align(Alignment.TopStart)
                    .fillMaxWidth()
                    .background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.80f), Color.Transparent)))
                    .padding(start = 8.dp, end = if (pane != null && maxWidth >= 480.dp) panelWidth + 24.dp else 8.dp, top = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                PlayerAction(Icons.AutoMirrored.Outlined.ArrowBack, "Back", onClick = ::goBack)
                Column(Modifier.weight(1f)) {
                    Text(title.name, color = Color.White, maxLines = 1,
                        overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
                    if (model.nativePlayback) {
                        val route = status?.videoOutput ?: "starting"
                        val decoder = status?.hardwareDecoder ?: "pending"
                        val transfer = status?.sourceTransfer ?: "unknown"
                        val display = if (displayHdr10Plus) "HDR10+ advertised" else "HDR10+ unavailable"
                        PlayerReadout("$route · $decoder · Source $transfer · Display $display")
                    } else if (info?.dolbyVisionSdr == true && status?.videoOutput == "gpu-next") {
                        PlayerReadout("Dolby Vision → SDR")
                    }
                    metrics?.takeIf { it.isNotEmpty() }?.let { PlayerReadout(it) }
                }
                if (pane == null) {
                    PlayerAction(Icons.Outlined.KeyboardArrowDown, "Hide controls") { controls = false }
                }
            }
            if (status?.offerNext == true && pane == null) {
                Row(
                    Modifier.align(Alignment.CenterEnd).padding(16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    FilledTonalButton(onClick = model::watchCredits) { Text("Watch credits") }
                    Button(onClick = model::playNext) { Text("Next episode") }
                }
            }
            TransportBar(
                model, status, info, showEpisodeSkips, splitControls, pane, ::openPane,
                Modifier.align(Alignment.BottomCenter).onSizeChanged { transportHeight = it.height },
            )
        }

        if (!controls && !locked && !metrics.isNullOrEmpty()) {
            Surface(
                Modifier.align(Alignment.TopStart).padding(12.dp),
                color = Color.Black.copy(alpha = 0.76f), shape = RoundedCornerShape(8.dp),
            ) {
                Box(Modifier.padding(horizontal = 8.dp, vertical = 5.dp)) { PlayerReadout(metrics) }
            }
        }

        pane?.let { shown ->
            if (controls && !locked) {
                val options = status?.options
                PlaybackSheet(
                    shown, model, title, status, info, options,
                    open = ::openPane, close = ::closePane,
                    lock = {
                        pane = null
                        fromSettings = false
                        controls = false
                        showUnlock = false
                        locked = true
                    },
                    modifier = Modifier.align(Alignment.CenterEnd)
                        .padding(end = 16.dp, top = 14.dp, bottom = with(density) { transportHeight.toDp() } + 8.dp)
                        .width(panelWidth).fillMaxHeight(),
                )
            }
        }
    }
}

@Composable
private fun PlayerReadout(text: String) {
    Text(text, color = Color.White.copy(alpha = 0.86f), maxLines = 2, overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.labelMedium)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TransportBar(
    model: PhoneModel,
    status: PlayerStatus?,
    info: PlaybackInfo?,
    showEpisodeSkips: Boolean,
    splitControls: Boolean,
    pane: PlayerPane?,
    open: (PlayerPane) -> Unit,
    modifier: Modifier = Modifier,
) {
    var dragPosition by remember { mutableStateOf<Float?>(null) }
    val duration = status?.duration?.toFloat()?.coerceAtLeast(0f) ?: 0f
    val limit = duration.coerceAtLeast(1f)
    val position = (dragPosition ?: status?.position?.toFloat() ?: 0f).coerceIn(0f, limit)
    val ready = status?.playing == true
    val seekable = ready && info?.seekable == true && duration > 0f
    val next = info?.next != null || status?.queue?.isNotEmpty() == true
    val accent = MaterialTheme.colorScheme.primary
    val paused = status?.paused == true
    val transport: @Composable () -> Unit = {
        if (showEpisodeSkips && info?.previous != null) {
            PlayerAction(PlaybackIcons.Previous, "Previous episode", ready, onClick = model::playPrevious)
        }
        PlayerAction(PlaybackIcons.BackTen, "Back 10 seconds", seekable) {
            model.seek((status?.position ?: 0.0) - 10)
        }
        FilledIconButton(
            onClick = model::pause, enabled = ready, modifier = Modifier.size(52.dp),
        ) {
            Icon(if (paused) Icons.Filled.PlayArrow else PlaybackIcons.Pause, if (paused) "Play" else "Pause")
        }
        PlayerAction(PlaybackIcons.ForwardTen, "Forward 10 seconds", seekable) {
            model.seek((status?.position ?: 0.0) + 10)
        }
        if (showEpisodeSkips && next && status?.offerNext != true) {
            PlayerAction(PlaybackIcons.Next, "Next episode", ready, onClick = model::playNext)
        }
    }
    val tools: @Composable () -> Unit = {
        if (model.playbackTracks.audio.size > 1) {
            PlayerAction(PlaybackIcons.Audio, "Audio: ${status?.audioLabel ?: "Default"}", ready,
                selected = pane == PlayerPane.AUDIO) { open(PlayerPane.AUDIO) }
        }
        if (status.hasCaptions(model)) {
            PlayerAction(PlaybackIcons.Captions, "Captions: ${status?.subtitleLabel ?: "Off"}", ready,
                selected = pane == PlayerPane.SUBTITLES ||
                    status?.subtitleLabel?.let { it != "Off" } == true) { open(PlayerPane.SUBTITLES) }
        }
        if (model.playingTitle?.kind == "Episode") {
            PlayerAction(Icons.AutoMirrored.Outlined.List, "Episodes", ready,
                selected = pane == PlayerPane.EPISODES) { open(PlayerPane.EPISODES) }
        }
        PlayerAction(Icons.Outlined.Settings, "Settings", ready, selected = pane == PlayerPane.SETTINGS) {
            open(PlayerPane.SETTINGS)
        }
    }
    Column(
        modifier.fillMaxWidth()
            .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.94f))))
            .padding(horizontal = 14.dp, vertical = 4.dp),
    ) {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(clock(position.toDouble()), color = Color.White, style = MaterialTheme.typography.labelMedium)
            if (duration > 0f) {
                Text("−${clock((duration - position).toDouble())}", color = Color.White,
                    style = MaterialTheme.typography.labelMedium)
            }
        }
        Slider(
            modifier = Modifier.fillMaxWidth().height(48.dp).semantics(mergeDescendants = true) {
                contentDescription = "Playback position"
                stateDescription = "${clock(position.toDouble())} of ${clock(duration.toDouble())}"
            },
            value = position,
            enabled = seekable,
            valueRange = 0f..limit,
            onValueChange = { dragPosition = it },
            onValueChangeFinished = { dragPosition?.let { model.seek(it.toDouble()) }; dragPosition = null },
            thumb = {
                Box(Modifier.width(14.dp).fillMaxHeight(), contentAlignment = Alignment.Center) {
                    Box(Modifier.size(14.dp).background(if (seekable) accent else Color.LightGray, CircleShape))
                }
            },
            track = {
                PlaybackTrack(it.value / limit, (status?.bufferedEnd ?: 0.0).toFloat() / limit, accent)
            },
        )
        if (splitControls) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center,
                verticalAlignment = Alignment.CenterVertically) { transport() }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) { tools() }
        } else {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                transport()
                Spacer(Modifier.weight(1f))
                tools()
            }
        }
    }
}

@Composable
private fun PlaybackTrack(played: Float, buffered: Float, accent: Color) {
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    Canvas(Modifier.fillMaxWidth().height(4.dp)) {
        fun band(fraction: Float, color: Color) {
            val width = size.width * fraction.coerceIn(0f, 1f)
            drawRoundRect(color, topLeft = Offset(if (rtl) size.width - width else 0f, 0f),
                size = Size(width, size.height), cornerRadius = CornerRadius(size.height / 2))
        }
        band(1f, Color.White.copy(alpha = 0.26f))
        band(buffered, Color.White.copy(alpha = 0.50f))
        band(played, accent)
    }
}

@Composable
private fun PlayerAction(
    icon: ImageVector,
    label: String,
    enabled: Boolean = true,
    selected: Boolean = false,
    onClick: () -> Unit,
) {
    val accent = MaterialTheme.colorScheme.primary
    IconButton(
        onClick = onClick, enabled = enabled, modifier = Modifier.size(48.dp)
            .semantics { if (selected) this.selected = true },
        colors = IconButtonDefaults.iconButtonColors(
            containerColor = if (selected) accent.copy(alpha = 0.22f) else Color.Transparent,
            contentColor = if (selected) accent else Color.White,
            disabledContentColor = Color.White.copy(alpha = 0.38f),
        ),
    ) { Icon(icon, label) }
}

@Composable
private fun PlaybackSheet(
    pane: PlayerPane,
    model: PhoneModel,
    title: Title,
    status: PlayerStatus?,
    info: PlaybackInfo?,
    options: PlaybackOptions?,
    open: (PlayerPane) -> Unit,
    close: () -> Unit,
    lock: () -> Unit,
    modifier: Modifier = Modifier,
) {
    // The video and Compose controls stay mounted behind this panel.
    val settingsScroll = rememberScrollState()
    Surface(
        modifier.semantics { paneTitle = pane.title }, shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surface.copy(alpha = 0.98f),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        shadowElevation = 12.dp,
    ) {
        Column {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Text(pane.title, Modifier.weight(1f).semantics { heading() }, fontWeight = FontWeight.SemiBold)
                IconButton(onClick = close) { Icon(Icons.Outlined.Close, "Close") }
            }
            HorizontalDivider()
            key(pane) {
                val scroll = if (pane == PlayerPane.SETTINGS) settingsScroll else rememberScrollState()
                Column(Modifier.weight(1f).verticalScroll(scroll)) {
                    when (pane) {
                        PlayerPane.SETTINGS -> if (options != null) {
                            SettingRow(PlayerPane.SPEED.title, speedLabel(options.speed)) { open(PlayerPane.SPEED) }
                            if (!model.nativePlayback) {
                                val framing = if (options.fill) "Fill" else "Fit"
                                SettingRow(PlayerPane.ZOOM.title, "${percent(options.zoom)} · $framing") {
                                    open(PlayerPane.ZOOM)
                                }
                                SettingRow(PlayerPane.SHADERS.title, shaderLabel(options.shader)) { open(PlayerPane.SHADERS) }
                            }
                            SettingSwitch("Performance overlay", options.performance) { enabled ->
                                model.playbackOptions { it.copy(performance = enabled) }
                            }
                            SettingRow(PlayerPane.QUALITY.title, qualityLabel(info)) { open(PlayerPane.QUALITY) }
                            SettingRow(PlayerPane.SLEEP.title, model.sleepTimerLabel()) { open(PlayerPane.SLEEP) }
                            if (model.playbackTracks.audio.isNotEmpty()) {
                                SettingRow(PlayerPane.AUDIO_SYNC.title, offsetLabel(options.audioDelayMs)) { open(PlayerPane.AUDIO_SYNC) }
                            }
                            if (status.hasCaptions(model)) {
                                SettingRow(PlayerPane.SUBTITLE_SYNC.title, offsetLabel(options.subtitleDelayMs)) {
                                    open(PlayerPane.SUBTITLE_SYNC)
                                }
                            }
                            if (title.kind == "Episode") {
                                SettingSwitch("Auto-Play Next", options.autoplay) { enabled ->
                                    model.playbackOptions { it.copy(autoplay = enabled) }
                                }
                            }
                            if (model.playbackTracks.audio.isNotEmpty()) {
                                SettingRow(PlayerPane.AUDIO.title, status?.audioLabel ?: "Default") { open(PlayerPane.AUDIO) }
                            }
                            if (status.hasCaptions(model)) {
                                SettingRow(PlayerPane.SUBTITLES.title, status?.subtitleLabel ?: "Off") { open(PlayerPane.SUBTITLES) }
                            }
                            if (info?.seekable == true && info.chapters.isNotEmpty()) {
                                SettingRow(PlayerPane.CHAPTERS.title, info.chapters.size.toString()) { open(PlayerPane.CHAPTERS) }
                            }
                            SettingRow(PlayerPane.VOLUME.title, percent(options.volume)) { open(PlayerPane.VOLUME) }
                            SettingRow("Lock controls", onClick = lock)
                        }
                        PlayerPane.SPEED -> for (speed in listOf(0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0)) {
                            OptionRow(speedLabel(speed), options?.speed == speed) {
                                model.playbackOptions { it.copy(speed = speed) }
                                close()
                            }
                        }
                        PlayerPane.ZOOM -> if (options != null) {
                            SettingSwitch("Fill screen", options.fill) { fill ->
                                model.playbackOptions { it.copy(fill = fill) }
                            }
                            for (zoom in listOf(1.0, 1.1, 1.25, 1.5, 2.0)) {
                                OptionRow(percent(zoom), options.zoom == zoom) {
                                    model.playbackOptions { it.copy(zoom = zoom) }
                                    close()
                                }
                            }
                        }
                        PlayerPane.SHADERS -> for (shader in PlayerShader.entries) {
                            OptionRow(shaderLabel(shader), options?.shader == shader) {
                                model.playbackOptions { it.copy(shader = shader) }
                                close()
                            }
                        }
                        PlayerPane.QUALITY -> {
                            Readout("Source", "Original file")
                            if (info?.dolbyVisionSdr == true && status?.videoOutput == "gpu-next") {
                                Readout("Video output", "Dolby Vision → SDR")
                            }
                            status?.hardwareDecoder?.takeIf { status.playing && status.videoOutput != null }?.let { decoder ->
                                Readout("Video decoder", when (decoder) {
                                    "mediacodec" -> "MediaCodec"
                                    "mediacodec-copy" -> "MediaCodec (copy-back)"
                                    "no" -> "Software"
                                    else -> decoder
                                })
                            }
                            info?.format?.takeIf { it.isNotBlank() }?.let { Readout("Container", it.uppercase(Locale.ROOT)) }
                            info?.bitrate?.takeIf { it > 0uL }?.let { Readout("Bitrate", bitrate(it)) }
                        }
                        PlayerPane.SLEEP -> for (timer in SleepTimer.entries) {
                            OptionRow(timer.label, model.sleepTimer == timer) {
                                model.chooseSleepTimer(timer)
                                close()
                            }
                        }
                        PlayerPane.AUDIO_SYNC, PlayerPane.SUBTITLE_SYNC -> if (options != null) {
                            val audio = pane == PlayerPane.AUDIO_SYNC
                            OffsetControl(if (audio) options.audioDelayMs else options.subtitleDelayMs) { delta ->
                                model.playbackOptions {
                                    val current = if (audio) it.audioDelayMs else it.subtitleDelayMs
                                    val shift = delta?.let { change -> (current + change).coerceIn(-5000, 5000) } ?: 0
                                    if (audio) it.copy(audioDelayMs = shift) else it.copy(subtitleDelayMs = shift)
                                }
                            }
                        }
                        PlayerPane.AUDIO -> for (track in model.playbackTracks.audio) {
                            OptionRow(track.name, status?.audioLabel == track.name) {
                                model.chooseAudio(track)
                                close()
                            }
                        }
                        PlayerPane.SUBTITLES -> {
                            OptionRow("Off", status?.subtitleLabel == "Off") {
                                model.chooseEmbeddedSubtitle(null)
                                close()
                            }
                            for (track in model.playbackTracks.subtitles) {
                                OptionRow(track.name, status?.subtitleLabel == track.name) {
                                    model.chooseEmbeddedSubtitle(track)
                                    close()
                                }
                            }
                        }
                        PlayerPane.CHAPTERS -> info?.chapters?.forEachIndexed { index, chapter ->
                            val current = info.chapters.indexOfLast { it.position <= (status?.position ?: 0.0) } == index
                            SettingRow(chapter.name ?: "Chapter ${index + 1}",
                                "${clock(chapter.position)}${if (current) "  ✓" else ""}") {
                                model.seek(chapter.position)
                                close()
                            }
                        } ?: Unit
                        PlayerPane.EPISODES -> EpisodeRows(model, title, status, info, close)
                        PlayerPane.VOLUME -> if (options != null) VolumeControl(options.volume) { volume ->
                            model.playbackOptions { it.copy(volume = volume) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun EpisodeRows(model: PhoneModel, title: Title, status: PlayerStatus?, info: PlaybackInfo?, close: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), horizontalArrangement = Arrangement.SpaceBetween) {
        TextButton(enabled = info?.previous != null, onClick = { model.playPrevious(); close() }) { Text("Previous episode") }
        TextButton(enabled = info?.next != null || status?.queue?.isNotEmpty() == true,
            onClick = { model.playNext(); close() }) { Text("Next episode") }
    }
    val queued = status?.queue.orEmpty()
    if (queued.isNotEmpty()) {
        Text("Up next", Modifier.padding(start = 16.dp, top = 8.dp), fontWeight = FontWeight.SemiBold)
        for (episode in queued) {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(episode.name, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                TextButton(onClick = { model.removeQueuedEpisode(episode) }) { Text("Remove") }
            }
        }
        HorizontalDivider()
    }
    val episodes = model.playbackEpisodes
    if (episodes == null) {
        CircularProgressIndicator(Modifier.padding(16.dp).size(22.dp), strokeWidth = 2.dp)
    } else if (episodes.isEmpty()) {
        Text("No episodes available", Modifier.padding(16.dp))
    } else {
        for (episode in episodes) {
            val current = episode.key == title.key
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                TextButton(
                    modifier = Modifier.weight(1f),
                    enabled = !current,
                    onClick = { model.chooseEpisode(episode); close() },
                ) { Text(episode.name, Modifier.fillMaxWidth(), maxLines = 1, overflow = TextOverflow.Ellipsis) }
                if (current) {
                    Text("Playing", Modifier.padding(end = 8.dp), style = MaterialTheme.typography.labelMedium)
                } else if (queued.none { it.key == episode.key }) {
                    TextButton(onClick = { model.chooseEpisode(episode, enqueue = true) }) { Text("Queue") }
                }
            }
            HorizontalDivider()
        }
    }
}

@Composable
private fun SettingRow(label: String, value: String? = null, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
        if (value != null) {
            Text(value, Modifier.widthIn(max = 132.dp), maxLines = 1, overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Text("›", Modifier.padding(start = 8.dp).clearAndSetSemantics {},
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
}

@Composable
private fun SettingSwitch(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 52.dp).toggleable(checked, role = Role.Switch, onValueChange = onChange)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
        Switch(checked = checked, onCheckedChange = null)
    }
    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
}

@Composable
private fun OptionRow(label: String, selected: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(role = Role.Button, onClick = onClick)
            .semantics { this.selected = selected }
            .padding(horizontal = 16.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, Modifier.weight(1f))
        if (selected) Text("✓", Modifier.clearAndSetSemantics {}, color = MaterialTheme.colorScheme.primary)
    }
}

@Composable
private fun Readout(label: String, value: String) {
    Row(Modifier.fillMaxWidth().padding(16.dp), horizontalArrangement = Arrangement.SpaceBetween) {
        Text(label)
        Text(value, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun OffsetControl(value: Int, update: (Int?) -> Unit) {
    Readout("Offset", offsetLabel(value))
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), horizontalArrangement = Arrangement.SpaceBetween) {
        TextButton(onClick = { update(-100) }, enabled = value > -5000) { Text("−100 ms") }
        TextButton(onClick = { update(null) }) { Text("Reset") }
        TextButton(onClick = { update(100) }, enabled = value < 5000) { Text("+100 ms") }
    }
}

@Composable
private fun VolumeControl(value: Double, change: (Double) -> Unit) {
    var drag by remember { mutableStateOf<Float?>(null) }
    Readout("Level", percent(drag?.toDouble() ?: value))
    Slider(
        value = drag ?: value.toFloat(), onValueChange = { drag = it },
        onValueChangeFinished = { drag?.let { change(it.toDouble()) }; drag = null },
        modifier = Modifier.padding(horizontal = 16.dp),
    )
    TextButton(onClick = { change(if (value == 0.0) 1.0 else 0.0) },
        modifier = Modifier.padding(start = 8.dp)) { Text(if (value == 0.0) "Unmute" else "Mute") }
}

private fun PlayerStatus?.hasCaptions(model: PhoneModel) =
    model.playbackTracks.subtitles.isNotEmpty() || this?.subtitleLabel?.let { it != "Off" } == true

private fun percent(value: Double) = "${(value * 100).roundToInt()}%"
private fun offsetLabel(value: Int) = "${if (value >= 0) "+" else "−"}${kotlin.math.abs(value)} ms"
private fun speedLabel(speed: Double) = if (speed == 1.0) "Normal"
    else "${String.format(Locale.ROOT, "%.2f", speed).trimEnd('0').trimEnd('.')}×"
private fun bitrate(bits: ULong) = String.format(Locale.ROOT, "%.1f Mbps", bits.toDouble() / 1_000_000)
private fun metricNumber(value: Double) = String.format(Locale.ROOT, "%.1f", value).removeSuffix(".0")
private fun qualityLabel(info: PlaybackInfo?) =
    info?.bitrate?.takeIf { it > 0uL }?.let { "Original ${bitrate(it)}" } ?: "Original"
private fun shaderLabel(shader: PlayerShader) = when (shader) {
    PlayerShader.OFF -> "Off"
    PlayerShader.SHARPEN -> "Sharpen"
    PlayerShader.SOFTEN -> "Soften"
}
