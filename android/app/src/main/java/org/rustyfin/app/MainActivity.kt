package org.rustyfin.app

import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.os.Build
import android.graphics.PixelFormat
import android.graphics.Rect
import android.view.Gravity
import kotlin.math.roundToInt
import android.os.Bundle
import android.text.format.Formatter
import android.view.Display
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.widget.FrameLayout
import androidx.activity.SystemBarStyle
import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.CancellationException
import org.rustyfin.bridge.Details
import org.rustyfin.bridge.DownloadOption
import org.rustyfin.bridge.BrowseLibrary
import org.rustyfin.bridge.NativeHdrFormat
import org.rustyfin.bridge.SavedDownload
import org.rustyfin.bridge.Selection
import org.rustyfin.bridge.Title
import java.util.Locale

class MainActivity : FragmentActivity() {
    private val model by viewModels<PhoneModel>()
    private val updateModel = viewModels<AppUpdateModel>()
    private val appUpdates by updateModel

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            val display = LocalView.current.display
            SideEffect { model.playbackDisplay = display }
            val saveFrame = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("image/png")) {
                model.saveCapturedFrame(it)
            }
            val requestFrame = { model.captureFrame { saveFrame.launch("RustyFin-frame.png") } }
            MaterialTheme(colorScheme = RustyFinColorScheme, typography = CinemaType, shapes = CinemaShapes) {
                val movieGrid = rememberLazyGridState()
                val showGrid = rememberLazyGridState()
                val collectionGrid = rememberLazyGridState()
                val savedScreens = rememberSaveableStateHolder()
                val playback = model.playingTitle
                val details = model.details
                val profile = model.profile
                var fullscreen by rememberSaveable { mutableStateOf(true) }
                val immersive = playback != null && fullscreen
                val configuration = LocalConfiguration.current
                val orientation = configuration.orientation
                val videoOrientation = if (fullscreen) Configuration.ORIENTATION_LANDSCAPE
                    else Configuration.ORIENTATION_PORTRAIT
                // Wait for phone rotation before creating the replacement Surface.
                val videoWindowReady = orientation == videoOrientation ||
                    isInMultiWindowMode ||
                    (Build.VERSION.SDK_INT >= Build.VERSION_CODES.BAKLAVA && configuration.smallestScreenWidthDp >= 600)
                val view = LocalView.current
                LaunchedEffect(playback != null) {
                    if (playback == null) fullscreen = true
                }
                LaunchedEffect(immersive, playback != null) {
                    requestedOrientation = if (immersive) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                    else if (playback != null) ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
                    else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                    val insets = WindowCompat.getInsetsController(window, view)
                    if (immersive) {
                        insets.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                        insets.hide(WindowInsetsCompat.Type.systemBars())
                    } else {
                        insets.show(WindowInsetsCompat.Type.systemBars())
                    }
                }
                var detailBackProgress by remember { mutableFloatStateOf(0f) }
                PredictiveBackHandler(playback != null || details != null || model.addingAccount || model.downloadsVisible ||
                    model.destination != BrowserDestination.HOME) { gesture ->
                    try {
                        gesture.collect { if (playback == null && details != null) detailBackProgress = it.progress }
                        when {
                            playback != null -> model.stop()
                            details != null -> model.closeDetails()
                            model.addingAccount -> model.addAccount(false)
                            else -> model.closeDestination()
                        }
                    } finally {
                        detailBackProgress = 0f
                    }
                }
                Surface(Modifier.fillMaxSize(), color = Canvas) {
                    Column(Modifier.fillMaxSize()) {
                        Box(Modifier.weight(1f)) {
                            when {
                                playback != null && videoWindowReady -> VideoScreen(
                                    model, playback, fullscreen, onToggleFullscreen = { fullscreen = !fullscreen },
                                    onSaveFrame = requestFrame,
                                )
                                playback != null || !model.ready -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                    CircularProgressIndicator()
                                }
                                profile == null || model.addingAccount -> SignInScreen(model)
                                details != null -> {
                                    val history = rememberSaveableStateHolder()
                                    val depth = model.detailDepth
                                    val entry = "$depth:${details.title.key.origin}:${details.title.key.id}"
                                    DisposableEffect(entry) {
                                        onDispose {
                                            if (model.detailDepth <= depth && model.details?.title?.key != details.title.key)
                                                history.removeState(entry)
                                        }
                                    }
                                    history.SaveableStateProvider(entry) {
                                        Box(Modifier.fillMaxSize().graphicsLayer {
                                            alpha = 1f - 0.35f * detailBackProgress
                                            scaleX = 1f - 0.04f * detailBackProgress
                                            scaleY = scaleX
                                        }) { DetailsScreen(model, details) }
                                    }
                                }
                                model.downloadsVisible -> savedScreens.SaveableStateProvider("downloads:${model.libraryProfile?.key}") {
                                    DownloadScreen(model)
                                }
                                else -> {
                                    val account = model.libraryProfile?.key
                                    when (model.destination) {
                                        BrowserDestination.SEARCH -> savedScreens.SaveableStateProvider("search:$account") {
                                            SearchScreen(model)
                                        }
                                        BrowserDestination.SETTINGS -> SettingsScreen(model, appUpdates)
                                        BrowserDestination.SHELF -> savedScreens.SaveableStateProvider("shelf:$account:${model.openShelf?.id}") {
                                            ShelfScreen(model)
                                        }
                                        BrowserDestination.HOME -> BrowserHome(model) { area ->
                                            Box(area) {
                                                if (model.tab == HomeTab.DISCOVER) {
                                                    savedScreens.SaveableStateProvider("discover:$account") { DiscoverScreen(model) }
                                                } else {
                                                    val grid = when (model.library) {
                                                        BrowseLibrary.MOVIES -> movieGrid
                                                        BrowseLibrary.SHOWS -> showGrid
                                                        BrowseLibrary.COLLECTIONS -> collectionGrid
                                                    }
                                                    LibraryScreen(model, grid)
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if (playback == null && profile != null && !model.addingAccount) CastControls(model.cast)
                    }
                }
                model.error?.let { message ->
                    AlertDialog(
                        onDismissRequest = model::dismissError,
                        title = { Text("RustyFin") },
                        text = { Text(message) },
                        confirmButton = { TextButton(onClick = model::dismissError) { Text("OK") } },
                        dismissButton = if (profile == null) {
                            { TextButton(onClick = model::signOut) { Text("Clear saved sign-in") } }
                        } else null,
                    )
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        model.foreground(true)
        if (updateModel.isInitialized()) appUpdates.permissionChanged()
    }

    override fun onPause() {
        model.foreground(false)
        super.onPause()
    }
}

@Composable
private fun SignInScreen(model: PhoneModel) {
    val owner = model.reauthenticating
    var address by rememberSaveable(owner?.key) { mutableStateOf(owner?.server.orEmpty()) }
    var username by rememberSaveable(owner?.key) { mutableStateOf(owner?.name.orEmpty()) }
    var password by remember(owner?.key) { mutableStateOf("") }
    val code = model.code
    val focus = LocalFocusManager.current
    val canSignIn = address.isNotBlank() && username.isNotBlank() && !model.busy
    val signIn: () -> Unit = {
        if (canSignIn) {
            focus.clearFocus()
            model.signIn(address, username, password)
            password = ""
        }
    }
    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding(), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 460.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp)
                .background(Panel, MaterialTheme.shapes.large).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            RustyFinWordmark(Modifier.width(168.dp).aspectRatio(4f).align(Alignment.CenterHorizontally))
            if (model.addingAccount) {
                TextButton(onClick = { model.addAccount(false) }) { Text("‹ Back") }
            }
            Text(if (owner == null) "Connect to Jellyfin" else "Sign in again",
                style = MaterialTheme.typography.headlineMedium)
            OutlinedTextField(
                address, { address = it }, label = { Text("Server address") },
                placeholder = { Text("https://jellyfin.example.com") }, singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next),
                readOnly = owner != null,
                enabled = !model.busy, modifier = Modifier.fillMaxWidth(),
            )
            if (code != null) {
                Text("Enter this code in a Jellyfin client where you’re already signed in.", color = Secondary)
                Text(code, style = MaterialTheme.typography.headlineLarge, color = PrimaryText)
                TextButton(onClick = model::cancelPairing) { Text("Cancel Quick Connect") }
            } else {
                OutlinedButton(
                    onClick = { model.quickConnect(address) }, enabled = address.isNotBlank() && !model.busy,
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("Quick Connect") }
            }
            HorizontalDivider(Modifier.padding(vertical = 4.dp))
            OutlinedTextField(
                username, { username = it }, label = { Text("Username") }, singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next),
                enabled = !model.busy, modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                password, { password = it }, label = { Text("Password") }, singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { signIn() }),
                visualTransformation = PasswordVisualTransformation(), enabled = !model.busy,
                modifier = Modifier.fillMaxWidth(),
            )
            LightButton("Sign in", enabled = canSignIn, click = signIn)
            if (model.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        }
    }
}

@Composable
private fun LibraryScreen(model: PhoneModel, grid: LazyGridState) {
    val restore = model.restoreGrid
    LaunchedEffect(restore) {
        if (restore != null && restore.index in 0..model.titles.size) {
            grid.scrollToItem(restore.index, restore.offset)
            model.gridRestored()
        }
    }
    val collections = model.library == BrowseLibrary.COLLECTIONS
    val columns = if (collections) GridCells.Adaptive(288.dp)
        else GridCells.Fixed(posterColumns(model.destinations.settings?.gridSize))
    LazyVerticalGrid(
        columns = columns, state = grid, modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item("controls", span = { androidx.compose.foundation.lazy.grid.GridItemSpan(maxLineSpan) }) {
            Column {
                if (model.libraryOffline) OfflineLibraryBanner(model)
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(model.tab.label, style = MaterialTheme.typography.headlineMedium)
                        Text("${model.total} titles", color = Secondary, style = MaterialTheme.typography.labelMedium)
                    }
                    TextButton(onClick = { model.loadLibrary(retry = true) }, enabled = !model.loadingLibrary) {
                        Text("Refresh")
                    }
                }
                LibraryQueryBar(model)
                if (model.loadingLibrary || model.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
                if (model.titles.isEmpty() && !model.loadingLibrary) {
                    Text("No titles to show", Modifier.padding(vertical = 12.dp), style = MaterialTheme.typography.titleLarge)
                    TextButton(onClick = { model.chooseLibraryQuery(filter = org.rustyfin.bridge.LibraryFilter.ALL) }) {
                        Text("Show all titles")
                    }
                    RecoveryActions(model)
                }
            }
        }
        items(model.titles, key = { "${it.key.origin}:${it.key.id}" }) { title ->
            if (title.kind == "BoxSet") {
                CollectionCover(model, title) {
                    model.openFromGrid(title, GridAnchor(grid.firstVisibleItemIndex, grid.firstVisibleItemScrollOffset))
                }
                return@items
            }
            val download = model.downloadedCopy(title)
            val offlineLabel = offlinePlaybackLabel(title, download, model.libraryOffline)
            Column(Modifier.clip(RoundedCornerShape(8.dp)).clickable(enabled = !model.busy) {
                model.openFromGrid(title, GridAnchor(grid.firstVisibleItemIndex, grid.firstVisibleItemScrollOffset))
            }) {
                Box(Modifier.alpha(if (offlineLabel == "Unavailable offline") 0.64f else 1f)) {
                    Poster(model, title, download = download, localOnly = model.libraryOffline)
                    FormatBadge(model, title)
                    if (!model.libraryOffline) {
                        val saved = download != null
                        Surface(color = Panel.copy(alpha = .9f), shape = RoundedCornerShape(4.dp),
                            modifier = Modifier.align(Alignment.BottomEnd).padding(4.dp)) {
                            if (saved) Icon(painterResource(R.drawable.ic_download), "Downloaded",
                                Modifier.padding(4.dp).size(16.dp), tint = Available)
                            else Icon(painterResource(R.drawable.ic_cloud_off), "Unavailable offline",
                                Modifier.padding(4.dp).size(16.dp), tint = Secondary)
                        }
                    }
                }
                Spacer(Modifier.height(5.dp))
                Text(title.name, maxLines = 2, overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.titleSmall)
                listOfNotNull(title.yearRating(model), title.runtimeSeconds?.let(::runtimeLabel)).joinToString(" · ").takeIf { it.isNotEmpty() }?.let {
                    Text(it, color = Secondary, style = MaterialTheme.typography.labelMedium)
                }
                offlineLabel?.let {
                    Text(it, color = if (download != null) Available else Secondary,
                        style = MaterialTheme.typography.labelSmall)
                    if (download != null && title.kind == "Movie") Text(download.description(),
                        color = Secondary, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
        if (model.titles.size < model.total) {
            item(span = { androidx.compose.foundation.lazy.grid.GridItemSpan(maxLineSpan) }) {
                TextButton(onClick = { model.loadLibrary(true) }, enabled = !model.loadingLibrary,
                    modifier = Modifier.fillMaxWidth()) { Text("Load more") }
            }
        }
    }
}

private fun offlinePlaybackLabel(title: Title, download: SavedDownload?, offline: Boolean): String? = when {
    !offline -> null
    download != null -> "Downloaded"
    title.kind == "BoxSet" -> null
    else -> "Unavailable offline"
}

@Composable
internal fun Poster(
    model: PhoneModel,
    title: Title,
    wide: Boolean = false,
    modifier: Modifier = Modifier.fillMaxWidth().aspectRatio(if (wide) 16f / 9f else 2f / 3f),
    download: SavedDownload? = null,
    localOnly: Boolean = false,
) {
    val saved = key(download?.key) {
        produceState<android.graphics.Bitmap?>(null) {
            if (download != null && !wide) value = model.downloadPoster(download)
        }.value
    }
    val image = saved ?: rememberArt(model, title, wide, localOnly)
    val show = image != null
    val alpha = if (model.inForeground && model.destinations.settings?.reduceMotion == false)
        androidx.compose.animation.core.animateFloatAsState(if (show) 1f else 0f, label = "Poster").value
        else if (show) 1f else 0f
    Box(modifier.clip(RoundedCornerShape(8.dp)).background(Brush.verticalGradient(listOf(Raised, Canvas))),
        contentAlignment = Alignment.Center) {
        if (image != null) {
            Image(image.asImageBitmap(), null, Modifier.fillMaxSize().alpha(alpha),
                contentScale = if (title.kind == "Season" || wide && !title.hasBackdrop) ContentScale.Fit else ContentScale.Crop)
        } else {
            Text(listOfNotNull(title.name, title.year?.toString()).joinToString("\n"),
                Modifier.padding(6.dp).clearAndSetSemantics {}, style = MaterialTheme.typography.labelMedium,
                maxLines = 4, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun DetailsScreen(model: PhoneModel, details: Details) {
    val title = details.title
    val chosen = model.selection
    val edition = details.editions.firstOrNull { it.id == chosen.edition } ?: details.editions.firstOrNull()
    var nativeOverride by rememberSaveable(title.key, edition?.id) { mutableStateOf<Boolean?>(null) }
    var downloadQualityOpen by rememberSaveable { mutableStateOf(false) }
    var automaticDownloadsOpen by rememberSaveable { mutableStateOf(false) }
    val singleVideo = title.kind in listOf("Movie", "Episode", "Video", "MusicVideo")
    val display = LocalView.current.display
    val supportedHdr = edition?.nativeHdr?.supportedOn(display) == true
    val nativeRequested = nativeOverride ?: supportedHdr
    val nativeEligible = singleVideo && !details.offline && !model.cast.routeSelected &&
        model.videoDecodeMode == VideoDecodeMode.HARDWARE &&
        (BuildConfig.NATIVE_HDR_PROTOTYPE || supportedHdr)
    val nativeAvailable = if (nativeEligible) {
        produceState<Boolean?>(null, model) { value = model.canUseNativeHdr() }.value
    } else false
    val playEnabled = !model.busy && (!nativeRequested || nativeAvailable != null)
    val useNative = if (BuildConfig.NATIVE_HDR_PROTOTYPE) nativeRequested && nativeAvailable == true else nativeOverride
    if (!details.offline && !model.cast.routeSelected) {
        LaunchedEffect(model, title.key) { model.showDetailTheme(title.key) }
    }
    if (title.kind == "BoxSet") {
        CollectionScreen(model, details)
        return
    }
    val seasons = details.children.filter { title.kind == "Series" && it.kind == "Season" }
    val selectedSeason = model.selectedChild(title.key) ?: details.nextEpisode?.seasonNumber?.let { number ->
        seasons.firstOrNull { it.indexNumber == number }?.key?.id
    }
    val season = seasons.firstOrNull { it.key.id == selectedSeason } ?: seasons.firstOrNull()
    var preview by remember(season?.key, details.offline) { mutableStateOf<Details?>(null) }
    var previewFailed by remember(season?.key, details.offline) { mutableStateOf(false) }
    LaunchedEffect(season?.key, details.offline) {
        if (season != null) try {
            preview = model.seasonPreview(season.key, details.title.key, details.offline)
        } catch (e: org.rustyfin.bridge.BridgeException) {
            previewFailed = true
        }
    }
    var related by remember(details.relatedKey, details.offline) { mutableStateOf<List<Title>?>(null) }
    var relatedFailed by remember(details.relatedKey, details.offline) { mutableStateOf(false) }
    var relatedAttempt by remember { mutableIntStateOf(0) }
    LaunchedEffect(details.relatedKey, details.offline, relatedAttempt) {
        val key = details.relatedKey ?: return@LaunchedEffect
        if (!details.offline) {
            relatedFailed = false
            try {
                related = model.similarTitles(key)
            } catch (_: org.rustyfin.bridge.BridgeException) {
                relatedFailed = true
            }
        }
    }
    var visibleEpisodes by rememberSaveable(season?.key) { mutableIntStateOf(12) }
    val episodes = if (season != null) preview?.children.orEmpty() else details.children
    val seasonPalette = rememberPalette(model, rememberArt(model, season, false, details.offline))
    val seasonTint = seasonPalette?.let { Color(it.surfaceArgb.toInt()) }
    val episodeList = season != null || title.kind == "Season" || (title.kind == "Series" && seasons.isEmpty())
    val displayed = when {
        episodeList -> episodes.take(visibleEpisodes)
        else -> details.children
    }
    val detailList = androidx.compose.foundation.lazy.rememberLazyListState()
    val scrolled by remember(detailList) { derivedStateOf { detailList.firstVisibleItemIndex > 0 } }
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        DestinationHeader(if (scrolled) title.name else when (title.kind) {
            "Series", "Season", "Episode" -> "Shows"
            "Movie" -> "Movies"
            else -> "Details"
        }, model::closeDetails, compact = scrolled) {
            val next = details.nextEpisode
            if (scrolled && (next != null || (singleVideo && (!details.offline || details.canPlayOffline)))) {
                val position = next?.resumeSeconds ?: details.resumeSeconds
                IconButton(onClick = {
                    if (next != null) model.playSeriesEpisode(next) else model.play(false, useNative)
                }, enabled = if (next != null) !model.busy else playEnabled) {
                    Icon(androidx.compose.material.icons.Icons.Filled.PlayArrow,
                        if (position > 0) "Resume ${title.name}" else "Play ${title.name}")
                }
            }
            if (!details.offline) CastRouteButton(model.cast)
        }
        if (model.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        LazyColumn(
            Modifier.fillMaxWidth().weight(1f), state = detailList,
            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item("header") {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    DetailsHeader(model, details)
                    if (!singleVideo && title.kind != "Person") FormatBadge(model, title, local = details.offline)
                    if (details.offline) {
                        if (singleVideo) model.downloadedCopy(title)?.let { saved ->
                            Text(saved.description(), style = MaterialTheme.typography.bodyMedium, color = Secondary)
                            FormatBadge(model, title, saved = saved)
                        }
                        if (details.canPlayOffline && details.nextEpisode == null) {
                            val resume = details.resumeSeconds > 0.0
                            LightButton(if (resume) "Resume offline at ${clock(details.resumeSeconds)}" else "Play offline",
                                enabled = !model.busy) { model.play(false) }
                            if (resume) {
                                OutlinedButton(onClick = { model.play(true) }, enabled = !model.busy) { Text("Play from beginning") }
                            }
                        } else if (singleVideo && details.downloads.isEmpty()) {
                            Text("Unavailable offline", color = Secondary)
                        }
                    }
                    if (singleVideo && !title.watched) DetailsProgress(title.runtimeSeconds, details.resumeSeconds,
                        title.episodeProgress.takeIf { title.kind == "Episode" })
                    details.nextEpisode?.let { next ->
                        NextEpisode(model, details, next)
                    }
                    if (singleVideo && !details.offline) {
                        val resume = details.resumeSeconds > 0.0
                        if (nativeAvailable == true) {
                            val label = if (BuildConfig.NATIVE_HDR_PROTOTYPE) "Native MediaCodec"
                                else "Native ${requireNotNull(edition?.nativeHdr).label}"
                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                Text(label, Modifier.weight(1f))
                                Switch(
                                    checked = nativeRequested,
                                    onCheckedChange = { nativeOverride = it },
                                    modifier = Modifier.semantics { contentDescription = label },
                                    enabled = !model.busy,
                                )
                            }
                        }
                        LightButton(if (resume) "Resume at ${clock(details.resumeSeconds)}" else "Play",
                            enabled = playEnabled) { model.play(false, useNative) }
                        if (resume) OutlinedButton(onClick = { model.play(true, useNative) }, enabled = playEnabled) {
                            Text("Play from beginning")
                        }
                    }
                }
            }
            if (!details.offline || !singleVideo) item("options") {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (edition != null && model.destinations.settings?.technicalBadges != false) {
                        FormatChip(title.name, edition.format, Modifier)
                        edition.baseLayer?.let { Text(it, color = Secondary, style = MaterialTheme.typography.bodySmall) }
                    }
                    details.overview?.takeIf { it.isNotBlank() }?.let { DetailsSynopsis(it) }
                    if (singleVideo && details.chapters.isNotEmpty()) {
                        ChapterStrip(model, details, edition?.id, playEnabled) { model.play(true, useNative, it) }
                    }
                    if (!details.offline) {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            if (title.kind == "Movie" || title.kind == "Series") {
                                for (up in listOf(true, false)) {
                                    FilterChip(selected = details.personalRating == up, enabled = !model.busy,
                                        onClick = { model.rate(details, up) },
                                        label = { Text(if (up) "Thumbs up" else "Thumbs down") })
                                }
                            }
                            if (singleVideo || title.kind == "Series") {
                                FilterChip(selected = title.watched, enabled = !model.busy,
                                    onClick = { model.toggleWatched(title) }, label = { Text("Watched") })
                            }
                            if (singleVideo || title.kind == "Series") {
                                OutlinedButton(onClick = { model.favourite(title) }, enabled = !model.busy) {
                                    Text(if (title.favourite) "Remove favourite" else "Favourite")
                                }
                            }
                            if (singleVideo) {
                                OutlinedButton(onClick = { downloadQualityOpen = true }, enabled = !model.busy) { Text("Save offline") }
                            } else if (title.kind != "Person") {
                                OutlinedButton(onClick = { model.queueDownload() }, enabled = !model.busy) { Text("Save all offline") }
                            }
                            if (details.seriesDownloads != null) {
                                OutlinedButton(onClick = { automaticDownloadsOpen = true }, enabled = !model.busy) {
                                    Text("Automatic downloads")
                                }
                            }
                        }
                    }
                    if (singleVideo && !details.offline) {
                        val audio = edition?.tracks.orEmpty().filter { it.kind == "Audio" }
                        val subtitles = edition?.tracks.orEmpty().filter { it.kind == "Subtitle" }
                        if (details.editions.size > 1 || audio.isNotEmpty() || subtitles.isNotEmpty())
                            Text("Playback tracks", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
                        if (edition != null && details.editions.size > 1) {
                            Choice("Edition", edition.name, details.editions.map { it.name }, !model.busy) { selected ->
                                model.choose(Selection(details.editions[selected].id, null, null))
                            }
                        }
                        if (audio.isNotEmpty()) {
                            Choice("Audio", audio.firstOrNull { it.index == chosen.audio }?.name ?: "Server default",
                                listOf("Server default") + audio.map { it.name }, !model.busy) { selected ->
                                model.choose(chosen.copy(audio = audio.getOrNull(selected - 1)?.index))
                            }
                        }
                        if (subtitles.isNotEmpty()) {
                            val selectedName = if (chosen.subtitle == -1) "Off"
                            else subtitles.firstOrNull { it.index == chosen.subtitle }?.name ?: "Server default"
                            Choice("Subtitles", selectedName, listOf("Server default", "Off") + subtitles.map { it.name },
                                !model.busy) { selected ->
                                model.choose(chosen.copy(subtitle = if (selected == 1) -1 else subtitles.getOrNull(selected - 2)?.index))
                            }
                        }
                    } else if (!singleVideo && seasons.isEmpty()) {
                        Text(when {
                            title.kind == "Person" -> "Titles"
                            else -> "Episodes"
                        }, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
                        if (details.children.isEmpty()) Text("No titles to show", color = Secondary)
                    }
                }
            }
            if (details.offline && singleVideo) details.overview?.takeIf { it.isNotBlank() }?.let {
                item("synopsis") { DetailsSynopsis(it) }
            }
            if (details.offline && details.canPlayOffline && singleVideo && details.chapters.isNotEmpty()) item("chapters") {
                ChapterStrip(model, details, edition?.id, playEnabled) { model.play(true, useNative, it) }
            }
            if (title.kind == "Series" || title.kind == "Season") item("spoilers") {
                Row(Modifier.fillMaxWidth().toggleable(value = details.hideUnwatchedPreviews,
                    enabled = !model.busy, role = androidx.compose.ui.semantics.Role.Switch,
                    onValueChange = { model.setHiddenPreviews(title.key, it) }).heightIn(min = 48.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Text("Hide unwatched previews", Modifier.weight(1f).padding(end = 12.dp))
                    Switch(checked = details.hideUnwatchedPreviews, onCheckedChange = null)
                }
            }
            if (season != null) item("season-picker") {
                SeasonPicker(model, seasons, season, details.offline) { model.selectChild(title.key, it) }
                TextButton(onClick = { model.open(season) }, enabled = !model.busy) { Text("Season details") }
                when {
                    previewFailed -> Text("Episodes unavailable", color = Secondary)
                    preview == null -> LinearProgressIndicator(Modifier.fillMaxWidth())
                    displayed.isEmpty() -> Text("No episodes", color = Secondary)
                    else -> Unit
                }
            }
            if (episodeList && episodes.isNotEmpty()) item("episode-strip") {
                SeasonHighlights(model, details, season, episodes, preview?.offline ?: details.offline, seasonTint)
            }
            if (!singleVideo) {
                items(displayed.size, key = { "child:" + displayed[it].key.id }) { index ->
                    val child = displayed[index]
                    val download = model.downloadedCopy(child)
                    val localOnly = preview?.offline ?: details.offline
                    DetailsChildRow(model, child, download, localOnly, offlinePlaybackLabel(child, download, localOnly),
                        hidePreview = episodeList && child.maskPreview(details.hideUnwatchedPreviews), tint = seasonTint)
                }
                if (episodeList && displayed.size < episodes.size) item("more-episodes") {
                    TextButton(onClick = { visibleEpisodes += 12 }) { Text("Show more episodes") }
                }
            }
            if (details.credits.isNotEmpty() && !details.offline) item("credits") { CreditsRow(model, details) }
            if (!details.offline && details.relatedKey != null) item("related") {
                if (relatedFailed || !related.isNullOrEmpty()) {
                    RelatedTitles(model, related.orEmpty(), relatedFailed) { relatedAttempt++ }
                } else if (related == null) LinearProgressIndicator(Modifier.fillMaxWidth())
            }
            if (!details.offline || !details.canPlayOffline || details.downloads.size > 1) {
                items(details.downloads.size) { index ->
                    val copy = details.downloads[index]
                    OutlinedButton(onClick = { model.playDownload(copy) }, enabled = !model.busy) {
                        Text("${copy.playLabel()} · ${listOfNotNull(copy.edition, copy.quality).joinToString(" · ")}")
                    }
                }
            }
        }
    }
    if (downloadQualityOpen && !details.offline) {
        DownloadQualityDialog(model, title, { downloadQualityOpen = false })
    }
    if (automaticDownloadsOpen && !details.offline) {
        details.seriesDownloads?.let { AutomaticDownloadsDialog(it, model::setSeriesSync) { automaticDownloadsOpen = false } }
    }
}

@Composable
private fun DownloadQualityDialog(model: PhoneModel, title: Title, dismiss: () -> Unit) {
    val choice = model.selection
    val context = LocalContext.current
    var failed by remember(title.key, choice) { mutableStateOf(false) }
    val options by produceState<List<DownloadOption>?>(null, title.key, choice) {
        try {
            value = model.downloadOptions(title, choice)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            failed = true
        }
    }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text("Download quality") },
        text = {
            val choices = options
            when {
                failed -> Text("Could not check available download qualities.")
                choices == null -> LinearProgressIndicator(Modifier.fillMaxWidth())
                choices.isEmpty() -> Text("This edition is unavailable for download.")
                else -> Column {
                    for (option in choices) {
                        val size = option.estimatedBytes?.let {
                            Formatter.formatFileSize(context, it.coerceAtMost(Long.MAX_VALUE.toULong()).toLong())
                        }
                        TextButton(onClick = {
                            dismiss()
                            model.queueDownload(option.rendition)
                        }, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp), enabled = !model.busy) {
                            Text(listOfNotNull(option.label, size?.let { "About $it" }).joinToString(" · "))
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = dismiss) { Text("Cancel") } },
    )
}

@Composable
internal fun LightButton(text: String, enabled: Boolean, click: () -> Unit) {
    Button(
        onClick = click, enabled = enabled, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
        colors = ButtonDefaults.buttonColors(containerColor = Color.White, contentColor = Canvas),
    ) {
        if (text.startsWith("Play") || text.startsWith("Resume") || text.endsWith("collection")) {
            Icon(androidx.compose.material.icons.Icons.Filled.PlayArrow, null, Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
        }
        Text(text, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun Choice(label: String, selected: String, options: List<String>, enabled: Boolean, choose: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Surface(onClick = { open = true }, enabled = enabled, color = Panel,
            shape = MaterialTheme.shapes.medium, modifier = Modifier.fillMaxWidth()) {
            Row(Modifier.heightIn(min = 52.dp).padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(label, color = Muted, style = MaterialTheme.typography.labelMedium)
                    Text(selected, style = MaterialTheme.typography.titleSmall)
                }
                Text("›", color = Secondary, style = MaterialTheme.typography.titleLarge)
            }
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEachIndexed { i, option ->
                DropdownMenuItem(text = { Text(option) }, onClick = { open = false; choose(i) })
            }
        }
    }
}

internal fun clock(seconds: Double): String {
    val time = seconds.toInt().coerceAtLeast(0)
    return if (time >= 3600) String.format(Locale.ROOT, "%d:%02d:%02d", time / 3600, time / 60 % 60, time % 60)
    else String.format(Locale.ROOT, "%d:%02d", time / 60, time % 60)
}

@Composable
private fun VideoScreen(
    model: PhoneModel,
    title: Title,
    fullscreen: Boolean,
    onToggleFullscreen: () -> Unit,
    onSaveFrame: () -> Unit,
) {
    val status = model.status
    val native = model.nativePlayback
    var aspect by remember(title.key) { mutableStateOf<Float?>(null) }
    val view = LocalView.current
    val displayHdr = if (native) model.playbackInfo?.nativeHdrFormat?.let { format ->
        "${format.label} ${if (format.supportedOn(view.display)) "advertised" else "unavailable"}"
    } else null
    LaunchedEffect(status?.videoAspect) {
        status?.videoAspect?.takeIf { it.isFinite() && it > 0.0 }?.let { aspect = it.toFloat() }
    }
    val window = if (fullscreen) Modifier.background(Color.Black) else Modifier.safeDrawingPadding()
    BoxWithConstraints(Modifier.fillMaxSize().then(window)) {
        val pictureWidth = maxWidth
        val pictureHeight = if (fullscreen) maxHeight else minOf(pictureWidth * (9f / 16f), maxHeight / 2)
        val ratio = aspect
        Box(Modifier.fillMaxWidth().height(pictureHeight).background(Color.Black)) {
            val density = androidx.compose.ui.platform.LocalDensity.current
            val viewportWidth = with(density) { pictureWidth.roundToPx() }
            val viewportHeight = with(density) { pictureHeight.roundToPx() }
            val nativeRect = status?.nativeVideoRect?.takeIf {
                it.viewportWidth == viewportWidth && it.viewportHeight == viewportHeight
            }
            val placement = when {
                !native -> null
                nativeRect != null -> Rect(nativeRect.left, nativeRect.top, nativeRect.right, nativeRect.bottom)
                ratio != null && viewportHeight > 0 -> {
                    val width = minOf(viewportWidth, (viewportHeight * ratio).roundToInt())
                    val height = (width / ratio).roundToInt()
                    val left = (viewportWidth - width) / 2
                    val top = (viewportHeight - height) / 2
                    Rect(left, top, left + width, top + height)
                }
                else -> null
            }
            key(native) {
                AndroidView(
                    factory = { context ->
                        FrameLayout(context).apply {
                            fun addSurface(subtitle: Boolean) {
                                addView(SurfaceView(context).apply {
                                    importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
                                    if (subtitle) {
                                        setZOrderMediaOverlay(true)
                                        holder.setFormat(PixelFormat.TRANSLUCENT)
                                    }
                                    holder.addCallback(object : SurfaceHolder.Callback {
                                        private var token = 0L

                                        override fun surfaceCreated(holder: SurfaceHolder) {
                                            token = NativeSurface.retain(holder.surface)
                                        }

                                        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                                            if (token != 0L) model.resized(Output(token, width, height, holder.surface), subtitle, native)
                                        }

                                        override fun surfaceDestroyed(holder: SurfaceHolder) {
                                            if (token != 0L) model.surfaceDestroyed(token)
                                            token = 0L
                                        }
                                    })
                                }, FrameLayout.LayoutParams(-1, -1))
                            }
                            addSurface(false)
                            if (native) addSurface(true)
                        }
                    },
                    modifier = Modifier.matchParentSize(),
                    update = { host ->
                        host.keepScreenOn = status?.paused == false
                        val video = host.getChildAt(0)
                        val params = video.layoutParams as FrameLayout.LayoutParams
                        val width = placement?.width()?.coerceAtLeast(1) ?: -1
                        val height = placement?.height()?.coerceAtLeast(1) ?: -1
                        val left = placement?.left ?: 0
                        val top = placement?.top ?: 0
                        if (params.width != width || params.height != height ||
                            params.leftMargin != left || params.topMargin != top) {
                            params.gravity = Gravity.TOP or Gravity.LEFT
                            params.width = width
                            params.height = height
                            params.leftMargin = left
                            params.topMargin = top
                            video.layoutParams = params
                        }
                    },
                )
            }
        }
        PlaybackOverlay(model, title, displayHdr, pictureHeight.takeUnless { fullscreen },
            onToggleFullscreen, onSaveFrame)

    }
}

@Suppress("DEPRECATION")
internal fun NativeHdrFormat.supportedOn(display: Display?): Boolean {
    val type = when (this) {
        NativeHdrFormat.HDR10 -> Display.HdrCapabilities.HDR_TYPE_HDR10
        NativeHdrFormat.HDR10_PLUS -> Display.HdrCapabilities.HDR_TYPE_HDR10_PLUS
        NativeHdrFormat.HLG -> Display.HdrCapabilities.HDR_TYPE_HLG
    }
    val types = if (android.os.Build.VERSION.SDK_INT >= 34) display?.mode?.supportedHdrTypes
        else display?.hdrCapabilities?.supportedHdrTypes
    return types?.contains(type) == true
}

private val NativeHdrFormat.label: String
    get() = when (this) {
        NativeHdrFormat.HDR10 -> "HDR10"
        NativeHdrFormat.HDR10_PLUS -> "HDR10+"
        NativeHdrFormat.HLG -> "HLG"
    }
