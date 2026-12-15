package org.rustyfin.app

import android.graphics.Bitmap
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.List
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.AbsoluteAlignment
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.filterNotNull
import org.rustyfin.bridge.ChapterCue
import org.rustyfin.bridge.PictureFraming
import org.rustyfin.bridge.PlaybackInfo
import org.rustyfin.bridge.PlaybackOptions
import org.rustyfin.bridge.PlayerShader
import org.rustyfin.bridge.PlayerStatus
import org.rustyfin.bridge.StreamPreference
import org.rustyfin.bridge.StreamQuality
import org.rustyfin.bridge.Title
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

private enum class PlayerPane(val title: String) {
    SETTINGS("Playback Settings"),
    SPEED("Playback Speed"),
    FRAMING("Picture framing"),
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

private data class PictureScrub(val start: Double, val position: Double)

internal val PictureFraming.label: String
    get() = when (this) {
        PictureFraming.FIT -> "Fit"
        PictureFraming.FILL -> "Fill"
        PictureFraming.CROP_BARS -> "Crop bars"
    }

@Composable
internal fun PlaybackOverlay(
    model: PhoneModel,
    title: Title,
    displayHdr: String?,
    compactPictureHeight: Dp?,
    onToggleFullscreen: () -> Unit,
    onSaveFrame: () -> Unit,
) {
    val fullscreen = compactPictureHeight == null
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
    var headerHeight by remember { mutableIntStateOf(0) }
    var transportHeight by remember { mutableIntStateOf(0) }
    var seekCue by remember(title.key) { mutableIntStateOf(0) }
    var pictureScrub by remember(title.key) { mutableStateOf<PictureScrub?>(null) }
    var timelinePreview by remember(title.key) { mutableStateOf<SeekPreview?>(null) }
    var zoomCue by remember(title.key) { mutableStateOf<Double?>(null) }
    val seekable = status?.playing == true && info?.seekable == true && duration > 0.0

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

    var backProgress by remember { mutableFloatStateOf(0f) }
    PredictiveBackHandler(enabled = pane != null || locked) { gesture ->
        try {
            gesture.collect { backProgress = it.progress }
            goBack()
        } finally {
            backProgress = 0f
        }
    }
    LaunchedEffect(title.key) {
        if (pane == PlayerPane.EPISODES) model.loadPlaybackEpisodes()
    }
    LaunchedEffect(seekCue) {
        if (seekCue != 0) {
            delay(800)
            seekCue = 0
        }
    }
    LaunchedEffect(title.key) {
        snapshotFlow { zoomCue }.filterNotNull().conflate().collect { zoom ->
            model.playbackOptions { it.copy(zoom = zoom) }
            delay(50)
        }
    }
    LaunchedEffect(zoomCue) {
        if (zoomCue != null) {
            delay(650)
            zoomCue = null
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        // Keep the picture and header fade edge-to-edge while placing controls outside the cutout.
        val cutout = if (fullscreen) WindowInsets.safeDrawing.union(WindowInsets.mandatorySystemGestures) else WindowInsets(0, 0, 0, 0)
        val density = LocalDensity.current
        val direction = LocalLayoutDirection.current
        val safeWidth = with(density) {
            maxWidth - (cutout.getLeft(this, direction) + cutout.getRight(this, direction)).toDp()
        }
        val panelWidth = if (safeWidth < 480.dp) (safeWidth - 24.dp).coerceAtLeast(0.dp)
            else (safeWidth * 0.46f).coerceIn(260.dp, 376.dp)
        val titleEndPadding = if (fullscreen && pane != null && safeWidth >= 480.dp) panelWidth + 24.dp else 8.dp
        val titleInsets = cutout.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top)
        val transportInsets = cutout.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom)
        val subtitlePosition = when {
            !fullscreen || !controls || locked -> 100.0
            transportHeight == 0 || maxHeight <= 0.dp -> 80.0
            else -> with(density) {
                val height = maxHeight.toPx()
                val chrome = transportHeight + 8.dp.toPx()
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
        val revealControls = if (controls || locked) Modifier else Modifier
            .onKeyEvent { event ->
                val activate = event.key == Key.Enter || event.key == Key.DirectionCenter || event.key == Key.Spacebar
                if (activate && event.type == KeyEventType.KeyUp) controls = true
                activate
            }
            .semantics {
                role = Role.Button
                contentDescription = "Show controls"
                onClick {
                    controls = true
                    true
                }
            }
            .focusable()
        val pictureAction = when {
            locked -> Modifier.clickable(
                interactionSource = null, indication = null, role = Role.Button,
                onClick = { showUnlock = !showUnlock },
            ).semantics {
                contentDescription = if (showUnlock) "Hide unlock button" else "Show unlock button"
            }
            pane != null -> Modifier.pointerInput(pane) {
                detectTapGestures(onTap = { closePane() })
            }
            else -> revealControls.playbackGestures(
                fullscreen = fullscreen,
                onTap = { controls = !controls },
                onSkip = if (seekable) { seconds ->
                    model.skip(seconds.toDouble())
                    seekCue = if ((seekCue > 0 && seconds > 0) || (seekCue < 0 && seconds < 0)) {
                        seekCue + seconds
                    } else seconds
                } else null,
                onChapter = if (seekable && chapters.isNotEmpty()) { direction ->
                    model.skipChapter(forward = direction > 0)
                } else null,
                onHoldSpeed = if (status?.playing == true && !status.paused) model::holdSpeed else null,
                onScrub = if (seekable) { fraction ->
                    val start = pictureScrub?.start ?: model.timelinePosition
                    pictureScrub = PictureScrub(start, (start + minOf(duration, 60.0) * fraction).coerceIn(0.0, duration))
                } else null,
                onScrubEnd = { commit ->
                    val draft = pictureScrub
                    if (commit && draft != null && abs(draft.position - draft.start) > 0.4) model.seek(draft.position)
                    pictureScrub = null
                },
                onZoom = if (fullscreen && status?.playing == true) { factor ->
                    val zoom = ((zoomCue ?: status.options.zoom) * factor).coerceIn(1.0, 2.0)
                    zoomCue = zoom
                } else null,
                onToggleFullscreen = {
                    controls = true
                    onToggleFullscreen()
                },
            )
        }
        val pictureModifier = if (compactPictureHeight == null) Modifier.fillMaxSize()
            else Modifier.fillMaxWidth().height(compactPictureHeight)
        Box(pictureModifier) {
            Box(
                Modifier.matchParentSize().background(Color.Black.copy(alpha = if (pane == null) 0f else 0.26f))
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
                    modifier = Modifier.align(Alignment.BottomEnd).windowInsetsPadding(transportInsets).padding(20.dp),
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
                        .onSizeChanged { headerHeight = it.height }
                        .windowInsetsPadding(titleInsets)
                        .padding(start = 8.dp, top = 4.dp, end = titleEndPadding),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    PlayerAction(Icons.AutoMirrored.Outlined.ArrowBack, "Back", onClick = ::goBack)
                    Column(Modifier.weight(1f)) {
                        Text(title.name, color = PrimaryText, maxLines = 1,
                            overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
                        if (status != null) PlayerReadout(status.options.framing.label)
                        if (model.nativePlayback) {
                            val route = status?.videoOutput ?: "starting"
                            val decoder = status?.hardwareDecoder ?: "pending"
                            val transfer = status?.sourceTransfer ?: "unknown"
                            val display = displayHdr ?: "HDR capability unknown"
                            PlayerReadout("$route · $decoder · Source $transfer · Display $display")
                        } else if (info?.dolbyVisionSdr == true && status?.videoOutput == "gpu-next") {
                            PlayerReadout("Dolby Vision → SDR")
                        }
                        metrics?.takeIf { it.isNotEmpty() }?.let { PlayerReadout(it) }
                    }
                    if (pane == null) {
                        PlayerAction(
                            if (fullscreen) PlaybackIcons.ExitFullscreen else PlaybackIcons.EnterFullscreen,
                            if (fullscreen) "Exit fullscreen" else "Enter fullscreen",
                            onClick = onToggleFullscreen,
                        )
                        PlayerAction(Icons.Outlined.KeyboardArrowDown, "Hide controls") { controls = false }
                    }
                }
                // Center prompts in the free space between the measured title and clocks.
                // In portrait the transport is already outside the picture.
                val prompt = Modifier.align(Alignment.CenterEnd)
                    .windowInsetsPadding(cutout.only(WindowInsetsSides.Horizontal))
                    .offset { IntOffset(0, if (fullscreen) (headerHeight - transportHeight) / 2 else 0) }
                    .padding(horizontal = 16.dp)
                val introEnd = status?.introEnd
                if (introEnd != null && seekable && pane == null && pictureScrub == null && timelinePreview == null) {
                    FilledTonalButton(onClick = { model.seek(introEnd) }, modifier = prompt) {
                        Text("Skip intro")
                    }
                } else if (status?.offerNext == true && pane == null) {
                    Row(
                        modifier = prompt,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        FilledTonalButton(onClick = model::watchCredits) { Text("Watch credits") }
                        Button(onClick = model::playNext) { Text("Next episode") }
                    }
                }
            }
            if (!locked && pane == null && seekCue != 0) {
                val side = if (seekCue < 0) AbsoluteAlignment.CenterLeft else AbsoluteAlignment.CenterRight
                val sign = if (seekCue < 0) "−" else "+"
                Surface(
                    Modifier.align(side).windowInsetsPadding(cutout).padding(horizontal = 24.dp),
                    color = PlayerColors.notice,
                    shape = CircleShape,
                ) {
                    Text(
                        "$sign${abs(seekCue)} s",
                        Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
                        color = PrimaryText, style = MaterialTheme.typography.labelLarge,
                    )
                }
            }
            if (!locked && pane == null) {
                val preview = pictureScrub?.let { SeekPreview(it.position, abs(it.position - it.start) <= 0.4) }
                    ?: timelinePreview
                if (preview != null) {
                    SeekPreviewCard(model, preview, chapters, Modifier.align(Alignment.Center).padding(12.dp))
                } else if (status?.speedBoost == true || zoomCue != null) {
                    val notice = if (status?.speedBoost == true) "2×" else percent(zoomCue ?: 1.0)
                    Surface(Modifier.align(Alignment.Center), color = PlayerColors.notice, shape = CircleShape) {
                        Text(notice, Modifier.padding(horizontal = 14.dp, vertical = 8.dp), color = PrimaryText)
                    }
                }
            }
            if (!controls && !locked && !metrics.isNullOrEmpty()) {
                Surface(
                    Modifier.align(Alignment.TopStart).windowInsetsPadding(titleInsets).padding(12.dp),
                    color = PlayerColors.notice, shape = RoundedCornerShape(8.dp),
                ) {
                    Box(Modifier.padding(horizontal = 8.dp, vertical = 5.dp)) { PlayerReadout(metrics) }
                }
            }
        }
        if (controls && !locked) {
            key(title.key) {
                val placement = if (compactPictureHeight == null) Modifier.align(Alignment.BottomCenter)
                    else Modifier.align(Alignment.TopCenter).padding(top = compactPictureHeight)
                TransportBar(
                    model, status, info, duration, chapters, pane, transportInsets, ::openPane,
                    onLock = if (fullscreen) ({
                        controls = false
                        pane = null
                        fromSettings = false
                        showUnlock = false
                        locked = true
                    }) else null,
                    onSeekPreview = { timelinePreview = it },
                    modifier = placement.onSizeChanged { transportHeight = it.height },
                )
            }
            if (compactPictureHeight != null && pane == null && status != null && transportHeight > 0) {
                val dockHeight = with(density) { transportHeight.toDp() }
                Column(Modifier.fillMaxSize().padding(top = compactPictureHeight + dockHeight)
                    .verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    run {
                        Surface(shape = MaterialTheme.shapes.medium, color = Panel) {
                            Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text("Picture framing", style = MaterialTheme.typography.titleMedium)
                                Text("Default · ${model.defaultPictureFraming.label}", color = Muted,
                                    style = MaterialTheme.typography.bodySmall)
                                FramingChips(model, status.options.framing)
                                Text(when (status.options.framing) {
                                    PictureFraming.FIT -> "Show the full frame at its original aspect ratio"
                                    PictureFraming.FILL -> "Crop the picture to fill the player"
                                    PictureFraming.CROP_BARS -> "Remove detected top and bottom bars"
                                }, style = MaterialTheme.typography.bodySmall, color = Secondary)
                            }
                        }
                    }
                    SettingRow("Speed", speedLabel(status.options.speed)) { openPane(PlayerPane.SPEED) }
                    if (model.playbackTracks.audio.isNotEmpty())
                        SettingRow("Audio", status.audioLabel ?: "Default") { openPane(PlayerPane.AUDIO) }
                    info?.next?.let { next ->
                        Text("Up next", style = MaterialTheme.typography.titleLarge)
                        SettingRow(next.name, next.runtimeSeconds?.let(::runtimeLabel), model::playNext)
                    }
                }
            }
            pane?.let { shown ->
                val options = status?.options
                val dockHeight = with(density) { transportHeight.toDp() }
                val placement = if (compactPictureHeight == null) {
                    Modifier.align(Alignment.CenterEnd)
                        .padding(end = 16.dp, top = 14.dp, bottom = dockHeight + 8.dp)
                } else {
                    Modifier.align(Alignment.BottomCenter)
                        .padding(top = compactPictureHeight + dockHeight + 8.dp, bottom = 8.dp)
                }
                PlaybackSheet(
                    shown, model, title, status, info, chapters, options,
                    open = ::openPane, close = ::closePane, saveFrame = onSaveFrame,
                    lock = {
                        pane = null
                        fromSettings = false
                        controls = false
                        showUnlock = false
                        locked = true
                    },
                    modifier = placement.windowInsetsPadding(cutout.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top))
                        .width(panelWidth).fillMaxHeight().graphicsLayer {
                            translationX = size.width * 0.12f * backProgress
                            alpha = 1f - 0.5f * backProgress
                        },
                )
            }
        }
    }
}

@Composable
private fun SeekPreviewCard(
    model: PhoneModel,
    preview: SeekPreview,
    chapters: List<ChapterCue>,
    modifier: Modifier,
) {
    val second = preview.seconds.toInt()
    val tile by produceState<Bitmap?>(null, second, model.playingTitle?.key) {
        delay(100)
        value = model.seekThumbnail(second.toDouble())
    }
    val index = chapters.indexOfLast { it.position <= preview.seconds }
    val title = chapters.getOrNull(index)?.label(index)
    Surface(modifier, color = PlayerColors.drawer, shape = RoundedCornerShape(12.dp)) {
        Column(Modifier.widthIn(max = 216.dp).padding(8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            tile?.let {
                Image(it.asImageBitmap(), contentDescription = null,
                    modifier = Modifier.heightIn(max = 104.dp).width(184.dp), contentScale = ContentScale.Fit)
            }
            Text(if (preview.cancel) "Release to cancel" else clock(preview.seconds),
                Modifier.padding(vertical = 4.dp), color = PrimaryText, style = MaterialTheme.typography.labelLarge)
            if (!preview.cancel && title != null) {
                Text(title, color = Secondary, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.labelMedium)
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
    contentInsets: WindowInsets,
    open: (PlayerPane) -> Unit,
    onLock: (() -> Unit)?,
    onSeekPreview: (SeekPreview?) -> Unit,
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
    val hasQueue = hasEpisodes || status?.queue?.isNotEmpty() == true
    val toolsWidth = (48 * (1 + (if (onLock != null) 1 else 0) + listOf(hasAudioChoices, hasCaptions, hasChapters, hasQueue).count { it })).dp

    Column(
        modifier.fillMaxWidth()
            .windowInsetsPadding(contentInsets)
            .padding(start = 16.dp, end = 16.dp, top = 3.dp, bottom = 2.dp),
    ) {
        PlaybackTimeline(
            duration, model.timelinePosition, status?.bufferedRanges.orEmpty(), chapters,
            seekable, showChapter = pane == null, onSeek = model::seek, onSkip = model::skip, onPreview = onSeekPreview,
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
                    PlayerAction(PlaybackIcons.Next, if (hasEpisodes) "Next episode" else "Next title",
                        ready, onClick = model::playNext)
                }
            }
            val tools: @Composable () -> Unit = {
                if (onLock != null) PlayerAction(Icons.Outlined.Lock, "Lock controls", ready, onClick = onLock)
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
                if (hasQueue) {
                    PlayerAction(Icons.AutoMirrored.Outlined.List, if (hasEpisodes) "Episodes" else "Queue", ready,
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
    saveFrame: () -> Unit,
    modifier: Modifier = Modifier,
) {
    // The video and Compose controls stay mounted behind this panel.
    val settingsScroll = rememberScrollState()
    val sheetTitle = if (pane == PlayerPane.EPISODES && title.kind != "Episode") "Queue" else pane.title
    Surface(
        modifier.semantics { paneTitle = sheetTitle }, shape = RoundedCornerShape(12.dp),
        color = Panel.copy(alpha = 0.97f),
        border = BorderStroke(1.dp, PlayerColors.edge),
        shadowElevation = 0.dp,
    ) {
        Column {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Text(sheetTitle, Modifier.weight(1f).semantics { heading() }, fontWeight = FontWeight.SemiBold)
                IconButton(onClick = close) { Icon(Icons.Outlined.Close, "Close") }
            }
            HorizontalDivider()
            key(pane) {
                val scroll = if (pane == PlayerPane.SETTINGS) settingsScroll else rememberScrollState()
                Column(Modifier.weight(1f).verticalScroll(scroll)) {
                    when (pane) {
                        PlayerPane.SETTINGS -> if (options != null) {
                            Box(Modifier.padding(horizontal = 16.dp)) {
                                FramingChips(model, options.framing)
                            }
                            SettingRow(PlayerPane.SPEED.title, speedLabel(options.speed)) { open(PlayerPane.SPEED) }
                            val framing = options.framing.label
                            val value = if (options.zoom == 1.0) framing else "$framing · ${percent(options.zoom)}"
                            SettingRow(PlayerPane.FRAMING.title, value) { open(PlayerPane.FRAMING) }
                            if (!model.nativePlayback) {
                                SettingRow(PlayerPane.SHADERS.title, shaderLabel(options.shader)) { open(PlayerPane.SHADERS) }
                            }
                            SettingSwitch("Performance overlay", options.performance) { enabled ->
                                model.playbackOptions { it.copy(performance = enabled) }
                            }
                            SettingRow(PlayerPane.QUALITY.title, qualityLabel(status?.quality)) { open(PlayerPane.QUALITY) }
                            if (status?.playing == true) SettingRow("Save frame", onClick = saveFrame)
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
                            SeriesTrackAction(model, status, info)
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
                        PlayerPane.FRAMING -> if (options != null) {
                            Column(Modifier.selectableGroup()) {
                                FramingOption(PictureFraming.FIT.label, "Show the full frame at its original aspect ratio",
                                    options.framing == PictureFraming.FIT) {
                                    model.choosePictureFraming(PictureFraming.FIT)
                                    close()
                                }
                                FramingOption(PictureFraming.FILL.label, "Crop the picture to fill the player",
                                    options.framing == PictureFraming.FILL) {
                                    model.choosePictureFraming(PictureFraming.FILL)
                                    close()
                                }
                                FramingOption(PictureFraming.CROP_BARS.label, "Keep the full width and trim black bars above and below",
                                    options.framing == PictureFraming.CROP_BARS) {
                                    model.choosePictureFraming(PictureFraming.CROP_BARS)
                                    close()
                                }
                            }
                            HorizontalDivider()
                            Text(
                                "Zoom",
                                Modifier.padding(start = 16.dp, top = 12.dp).semantics { heading() },
                                style = MaterialTheme.typography.labelLarge,
                            )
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
                            status?.let { playing ->
                                val readout = listOfNotNull(
                                    playing.sourceTransfer?.let { "Source transfer · $it" },
                                    playing.videoOutput?.let { "Renderer · $it" },
                                    playing.hardwareDecoder?.let { "Decoder · $it" },
                                    playing.rendererTargetTransfer?.let { "Renderer target transfer · $it" },
                                )
                                readout.forEach { Text(it, Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
                                    style = MaterialTheme.typography.bodySmall, color = Secondary) }
                            }
                            val quality = status?.quality
                            if (quality != null) {
                                Readout("Delivery", quality.delivery)
                                Readout("Source video", quality.sourceVideo)
                                Readout("Playback video", quality.playbackVideo)
                                quality.transcodeReason?.let { Readout("Transcode reason", it) }
                            }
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
                            if (quality?.canChange == true) {
                                val choices = listOf(StreamPreference.Automatic, StreamPreference.Original) +
                                    streamBitrateLimits.map { StreamPreference.Capped(it) }
                                if (quality.changing) Text("Changing quality…", Modifier.padding(16.dp))
                                for (choice in choices) {
                                    val label = when (choice) {
                                        StreamPreference.Automatic -> "Automatic"
                                        StreamPreference.Original -> "Original"
                                        is StreamPreference.Capped -> bitrate(choice.bitsPerSecond.toULong())
                                    }
                                    OptionRow(label, quality.preference == choice, enabled = !quality.changing) {
                                        model.chooseQuality(choice)
                                    }
                                }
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
                        PlayerPane.AUDIO -> {
                            for (track in model.playbackTracks.audio) {
                                OptionRow(track.name, status?.audioLabel == track.name) {
                                    model.chooseAudio(track)
                                    close()
                                }
                            }
                            SeriesTrackAction(model, status, info)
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
                            SeriesTrackAction(model, status, info)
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
    val isEpisode = title.kind == "Episode"
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), horizontalArrangement = Arrangement.SpaceBetween) {
        if (isEpisode) {
            TextButton(enabled = info?.previous != null, onClick = { model.playPrevious(); close() }) { Text("Previous episode") }
        }
        TextButton(enabled = info?.next != null || status?.queue?.isNotEmpty() == true,
            onClick = { model.playNext(); close() }) { Text(if (isEpisode) "Next episode" else "Next title") }
    }
    val queued = status?.queue.orEmpty()
    if (queued.isNotEmpty()) {
        Text("Up next", Modifier.padding(start = 16.dp, top = 8.dp), fontWeight = FontWeight.SemiBold)
        for (episode in queued) {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                TextButton(modifier = Modifier.weight(1f), onClick = { model.chooseEpisode(episode); close() }) {
                    Text(episode.name, Modifier.fillMaxWidth(), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                TextButton(onClick = { model.removeQueuedEpisode(episode) }) { Text("Remove") }
            }
        }
        HorizontalDivider()
    }
    if (!isEpisode) return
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
private fun FramingChips(model: PhoneModel, current: PictureFraming) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        PictureFraming.entries.forEach { mode ->
            FilterChip(selected = mode == current, onClick = { model.choosePictureFraming(mode) },
                label = { Text(mode.label) })
        }
    }
}

@Composable
private fun FramingOption(label: String, description: String, selected: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp)
            .selectable(selected, role = Role.RadioButton, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        RadioButton(selected, onClick = null)
        Column {
            Text(label)
            Text(description, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun OptionRow(
    label: String, selected: Boolean, detail: String? = null, enabled: Boolean = true, onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(enabled = enabled, role = Role.Button, onClick = onClick)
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
private fun SeriesTrackAction(model: PhoneModel, status: PlayerStatus?, info: PlaybackInfo?) {
    if (info?.canApplySeriesTracks == true) {
        TextButton(
            onClick = model::saveSeriesTracks,
            enabled = status?.playing == true && !status.quality.changing && !model.busy,
            modifier = Modifier.padding(horizontal = 8.dp),
        ) { Text("Apply to this series") }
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
internal fun bitrate(bits: ULong) = String.format(Locale.ROOT, "%.1f Mbps", bits.toDouble() / 1_000_000)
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
