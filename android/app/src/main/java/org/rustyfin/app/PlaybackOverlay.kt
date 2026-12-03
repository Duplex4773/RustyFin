package org.rustyfin.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.rustyfin.bridge.ChapterCue
import org.rustyfin.bridge.PlaybackInfo
import org.rustyfin.bridge.PlaybackOptions
import org.rustyfin.bridge.PlayerShader
import org.rustyfin.bridge.PlayerStatus
import org.rustyfin.bridge.StreamQuality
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
    val duration = status?.duration?.takeIf { it.isFinite() && it > 0.0 } ?: 0.0
    val chapters = remember(info?.chapters, duration) {
        info?.chapters.orEmpty()
            .filter { it.position.isFinite() && it.position >= 0.0 && (duration == 0.0 || it.position < duration) }
            .sortedBy { it.position }
    }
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
        val metrics = status?.metrics?.let { metrics ->
            listOfNotNull(
                metrics.size, metrics.fps?.toDoubleOrNull()?.let { "${metricNumber(it)} fps" },
                metrics.decoder?.let { if (it == "no") "Software decode" else it },
                metrics.dropped?.let { "$it output drops" },
                metrics.decoderDropped?.let { "$it decoder drops" },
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

        val waiting = when {
            status?.playing != true -> "Loading media"
            status.buffering && !status.paused -> "Buffering"
            else -> null
        }
        if (!locked && waiting != null) {
            Surface(
                Modifier.align(Alignment.Center).semantics(mergeDescendants = true) {
                    liveRegion = LiveRegionMode.Polite
                },
                shape = CircleShape, color = PlayerColors.notice,
            ) {
                Row(Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(Modifier.size(18.dp).clearAndSetSemantics {}, strokeWidth = 2.dp)
                    Text(waiting, color = PrimaryText, style = MaterialTheme.typography.labelLarge)
                }
            }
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
                    .background(Brush.verticalGradient(
                        0f to PlayerColors.title,
                        0.75f to PlayerColors.title,
                        1f to Color.Transparent,
                    ))
                    .padding(start = 8.dp, end = if (pane != null && maxWidth >= 480.dp) panelWidth + 24.dp else 8.dp, top = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                PlayerAction(Icons.AutoMirrored.Outlined.ArrowBack, "Back", onClick = ::goBack)
                Column(Modifier.weight(1f)) {
                    Text(title.name, color = PrimaryText, maxLines = 1,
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
            key(title.key) {
                TransportBar(
                    model, status, info, duration, chapters, pane, ::openPane,
                    Modifier.align(Alignment.BottomCenter).onSizeChanged { transportHeight = it.height },
                )
            }
        }

        if (!controls && !locked && !metrics.isNullOrEmpty()) {
            Surface(
                Modifier.align(Alignment.TopStart).padding(12.dp),
                color = PlayerColors.notice, shape = RoundedCornerShape(8.dp),
            ) {
                Box(Modifier.padding(horizontal = 8.dp, vertical = 5.dp)) { PlayerReadout(metrics) }
            }
        }

        pane?.let { shown ->
            if (controls && !locked) {
                val options = status?.options
                PlaybackSheet(
                    shown, model, title, status, info, chapters, options,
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
    Text(text, color = Secondary, maxLines = 2, overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.labelMedium)
}

@Composable
private fun TransportBar(
    model: PhoneModel,
    status: PlayerStatus?,
    info: PlaybackInfo?,
    duration: Double,
    chapters: List<ChapterCue>,
    pane: PlayerPane?,
    open: (PlayerPane) -> Unit,
    modifier: Modifier = Modifier,
) {
    val ready = status?.playing == true
    val seekable = ready && info?.seekable == true && duration > 0.0
    val next = status?.offerNext != true && (info?.next != null || status?.queue?.isNotEmpty() == true)
    val previous = info?.previous != null
    val paused = status?.paused == true
    val hasAudioChoices = model.playbackTracks.audio.size > 1
    val hasCaptions = status.hasCaptions(model)
    val hasChapters = info?.seekable == true && chapters.isNotEmpty()
    val hasEpisodes = model.playingTitle?.kind == "Episode"
    val toolsWidth = (48 * (1 + listOf(hasAudioChoices, hasCaptions, hasChapters, hasEpisodes).count { it })).dp

    val dockShape = RoundedCornerShape(16.dp)
    Column(
        modifier.fillMaxWidth()
            // Keep the glass and timeline legible over bright video.
            .background(Color.Black.copy(alpha = 0.55f), dockShape)
            .background(Brush.verticalGradient(listOf(PlayerColors.dockTop, PlayerColors.dock)), dockShape)
            .border(1.dp, PlayerColors.edge, dockShape)
            .padding(start = 16.dp, end = 16.dp, top = 6.dp, bottom = 4.dp),
    ) {
        PlaybackTimeline(
            duration, model.timelinePosition, status?.bufferedRanges.orEmpty(), chapters,
            seekable, showChapter = pane == null, onSeek = model::seek, onSkip = model::skip,
        )
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val width = maxWidth
            val centerWidth = 148.dp // Two 48 dp skip targets around the 52 dp play button.
            val split = width < centerWidth + toolsWidth + 12.dp
            val transportWidth = if (split) width else width - toolsWidth - 12.dp
            val episodeWidth = (48 * listOf(previous, next).count { it }).dp
            val showEpisodeSkips = transportWidth >= centerWidth + episodeWidth
            val transport: @Composable () -> Unit = {
                if (showEpisodeSkips && previous) {
                    PlayerAction(PlaybackIcons.Previous, "Previous episode", ready, onClick = model::playPrevious)
                }
                PlayerAction(PlaybackIcons.BackTen, "Back 10 seconds", seekable, tint = PrimaryText) { model.skip(-10.0) }
                FilledIconButton(
                    onClick = model::pause, enabled = ready, modifier = Modifier.size(52.dp),
                    colors = IconButtonDefaults.filledIconButtonColors(containerColor = PrimaryText, contentColor = Canvas),
                ) {
                    Icon(if (paused) Icons.Filled.PlayArrow else PlaybackIcons.Pause, if (paused) "Play" else "Pause")
                }
                PlayerAction(PlaybackIcons.ForwardTen, "Forward 10 seconds", seekable, tint = PrimaryText) { model.skip(10.0) }
                if (showEpisodeSkips && next) {
                    PlayerAction(PlaybackIcons.Next, "Next episode", ready, onClick = model::playNext)
                }
            }
            val tools: @Composable () -> Unit = {
                if (hasAudioChoices) {
                    PlayerAction(PlaybackIcons.Audio, "Audio: ${status?.audioLabel ?: "Default"}", ready,
                        selected = pane == PlayerPane.AUDIO) { open(PlayerPane.AUDIO) }
                }
                if (hasCaptions) {
                    PlayerAction(PlaybackIcons.Captions, "Captions: ${status?.subtitleLabel ?: "Off"}", ready,
                        selected = pane == PlayerPane.SUBTITLES ||
                            status?.subtitleLabel?.let { it != "Off" } == true) { open(PlayerPane.SUBTITLES) }
                }
                if (hasChapters) {
                    PlayerAction(PlaybackIcons.Chapters, "Chapters", seekable,
                        selected = pane == PlayerPane.CHAPTERS) { open(PlayerPane.CHAPTERS) }
                }
                if (hasEpisodes) {
                    PlayerAction(Icons.AutoMirrored.Outlined.List, "Episodes", ready,
                        selected = pane == PlayerPane.EPISODES) { open(PlayerPane.EPISODES) }
                }
                PlayerAction(Icons.Outlined.Settings, "Settings", ready, selected = pane == PlayerPane.SETTINGS) {
                    open(PlayerPane.SETTINGS)
                }
            }
            if (split) {
                Column {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically) { transport() }
                    val toolRow = Modifier.fillMaxWidth().then(
                        if (toolsWidth > width) Modifier.horizontalScroll(rememberScrollState()) else Modifier,
                    )
                    Row(toolRow, horizontalArrangement = Arrangement.Center) { tools() }
                }
            } else {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    transport()
                    Spacer(Modifier.weight(1f))
                    tools()
                }
            }
        }
    }
}

@Composable
private fun PlayerAction(
    icon: ImageVector,
    label: String,
    enabled: Boolean = true,
    selected: Boolean = false,
    tint: Color = Secondary,
    onClick: () -> Unit,
) {
    IconButton(
        onClick = onClick, enabled = enabled, modifier = Modifier.size(48.dp)
            .semantics { if (selected) this.selected = true },
        colors = IconButtonDefaults.iconButtonColors(
            containerColor = if (selected) Selected else Color.Transparent,
            contentColor = if (selected) PrimaryText else tint,
            disabledContentColor = Muted,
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
    chapters: List<ChapterCue>,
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
        color = PlayerColors.drawer,
        border = BorderStroke(1.dp, PlayerColors.edge),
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
                            SettingRow(PlayerPane.QUALITY.title, qualityLabel(status?.quality)) { open(PlayerPane.QUALITY) }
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
                            if (info?.seekable == true && chapters.isNotEmpty()) {
                                SettingRow(PlayerPane.CHAPTERS.title, chapters.size.toString()) { open(PlayerPane.CHAPTERS) }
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
                            val quality = status?.quality
                            Readout("Source", when {
                                quality?.adaptive == true -> "Adaptive remote stream"
                                quality?.serverSdr == true -> "Jellyfin SDR stream"
                                else -> "Original file"
                            })
                            if (quality?.serverSdr != true && info?.dolbyVisionSdr == true && status?.videoOutput == "gpu-next") {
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
                            quality?.format?.takeIf { it.isNotBlank() }?.let { Readout("Format", it) }
                            quality?.bitrate?.takeIf { it > 0uL }?.let {
                                Readout(if (quality.serverSdr) "Bitrate limit" else "Bitrate", bitrate(it))
                            }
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
                        PlayerPane.CHAPTERS -> {
                            val current = chapters.indexOfLast { it.position <= model.timelinePosition }
                            chapters.forEachIndexed { index, chapter ->
                                OptionRow(chapter.label(index), index == current, detail = clock(chapter.position)) {
                                    model.seek(chapter.position)
                                    close()
                                }
                            }
                        }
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
private fun OptionRow(label: String, selected: Boolean, detail: String? = null, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(role = Role.Button, onClick = onClick)
            .semantics { this.selected = selected }
            .padding(horizontal = 16.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, Modifier.weight(1f))
        if (detail != null) {
            Text(detail, Modifier.padding(start = 10.dp), maxLines = 1,
                style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (selected) Text("✓", Modifier.padding(start = 8.dp).clearAndSetSemantics {}, color = MaterialTheme.colorScheme.primary)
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
        colors = SliderDefaults.colors(
            thumbColor = PrimaryText, activeTrackColor = Secondary, inactiveTrackColor = PlayerColors.rail,
        ),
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
private fun qualityLabel(quality: StreamQuality?): String {
    val label = when {
        quality?.adaptive == true -> "Adaptive SDR"
        quality?.serverSdr == true -> "Server SDR"
        else -> "Original"
    }
    return quality?.bitrate?.takeIf { it > 0uL }?.let { "$label ${bitrate(it)}" } ?: label
}
private fun shaderLabel(shader: PlayerShader) = when (shader) {
    PlayerShader.OFF -> "Off"
    PlayerShader.SHARPEN -> "Sharpen"
    PlayerShader.SOFTEN -> "Soften"
}
