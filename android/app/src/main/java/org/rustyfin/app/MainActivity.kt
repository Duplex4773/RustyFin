package org.rustyfin.app

import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.PixelFormat
import android.os.Bundle
import android.view.Display
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import org.rustyfin.bridge.Details
import org.rustyfin.bridge.BrowseLibrary
import org.rustyfin.bridge.Selection
import org.rustyfin.bridge.Title
import java.util.Locale

private val Canvas = Color(0xFF0C1015)
private val Panel = Color(0xFF121820)
private val Raised = Color(0xFF17202B)
private val Coral = Color(0xFFFF6B4A)
private val Secondary = Color(0xFFA8B4C0)
private val Scheme = darkColorScheme(
    background = Canvas, surface = Panel, surfaceContainer = Raised,
    primary = Coral, onPrimary = Color(0xFF27100B),
    onBackground = Color(0xFFF7F7F8), onSurface = Color(0xFFF7F7F8),
    onSurfaceVariant = Secondary,
)

class MainActivity : ComponentActivity() {
    private val model by viewModels<PhoneModel>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            MaterialTheme(colorScheme = Scheme) {
                val movieGrid = rememberLazyGridState()
                val showGrid = rememberLazyGridState()
                val playback = model.playingTitle
                val details = model.details
                val profile = model.profile
                val orientation = LocalConfiguration.current.orientation
                val view = LocalView.current
                LaunchedEffect(playback != null) {
                    requestedOrientation = if (playback != null) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                    else ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
                    val insets = WindowCompat.getInsetsController(window, view)
                    if (playback != null) {
                        insets.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                        insets.hide(WindowInsetsCompat.Type.systemBars())
                    } else {
                        insets.show(WindowInsetsCompat.Type.systemBars())
                    }
                }
                BackHandler(playback != null || details != null || model.addingAccount || model.downloadsVisible) {
                    when {
                        playback != null -> model.stop()
                        details != null -> model.closeDetails()
                        model.addingAccount -> model.addAccount(false)
                        else -> model.selectLibrary(model.library)
                    }
                }
                Surface(Modifier.fillMaxSize(), color = Canvas) {
                    when {
                        playback != null -> VideoScreen(model, playback)
                        !model.ready -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator()
                        }
                        profile == null || model.addingAccount -> SignInScreen(model)
                        details != null -> key(details.title.key) { DetailsScreen(model, details) }
                        model.downloadsVisible -> DownloadScreen(model)
                        orientation == Configuration.ORIENTATION_PORTRAIT ->
                            LibraryScreen(model, if (model.library == BrowseLibrary.MOVIES) movieGrid else showGrid)
                        else -> Unit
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
    }

    override fun onPause() {
        model.foreground(false)
        super.onPause()
    }
}

@Composable
private fun SignInScreen(model: PhoneModel) {
    var address by rememberSaveable { mutableStateOf("") }
    var username by rememberSaveable { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    val code = model.code
    Box(Modifier.fillMaxSize().safeDrawingPadding().imePadding(), contentAlignment = Alignment.Center) {
        Column(
            Modifier.widthIn(max = 460.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("RustyFin", style = MaterialTheme.typography.displaySmall, fontWeight = FontWeight.Bold, color = Coral)
            if (model.addingAccount) {
                TextButton(onClick = { model.addAccount(false) }) { Text("‹ Back") }
            }
            Text("Connect to Jellyfin", style = MaterialTheme.typography.titleLarge)
            OutlinedTextField(
                address, { address = it }, label = { Text("Server address") },
                placeholder = { Text("https://jellyfin.example.com") }, singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                enabled = !model.busy, modifier = Modifier.fillMaxWidth(),
            )
            if (code != null) {
                Text("Enter this code in a Jellyfin client where you’re already signed in.", color = Secondary)
                Text(code, style = MaterialTheme.typography.headlineLarge, color = Coral)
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
                enabled = !model.busy, modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                password, { password = it }, label = { Text("Password") }, singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                visualTransformation = PasswordVisualTransformation(), enabled = !model.busy,
                modifier = Modifier.fillMaxWidth(),
            )
            LightButton("Sign in", enabled = address.isNotBlank() && username.isNotBlank() && !model.busy) {
                model.signIn(address, username, password)
                password = ""
            }
            if (model.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        }
    }
}

@Composable
private fun LibraryScreen(model: PhoneModel, grid: LazyGridState) {
    val restore = model.restoreGrid
    LaunchedEffect(restore) {
        if (restore != null && restore.index in model.titles.indices) {
            grid.scrollToItem(restore.index, restore.offset)
            model.gridRestored()
        }
    }
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("RustyFin", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold, color = Coral)
                model.profile?.let {
                    Text("Active account · ${it.name}", color = Secondary,
                        style = MaterialTheme.typography.labelMedium, maxLines = 1)
                }
            }
            var accountsOpen by remember { mutableStateOf(false) }
            Box {
                TextButton(onClick = { accountsOpen = true }, enabled = !model.busy) {
                    Text(model.libraryProfile?.name?.let { "Library · $it" } ?: "Libraries")
                }
                DropdownMenu(expanded = accountsOpen, onDismissRequest = { accountsOpen = false }) {
                    for (account in model.profiles) {
                        DropdownMenuItem(text = { Text("Browse ${account.name}") }, onClick = {
                            accountsOpen = false
                            model.browse(account)
                        })
                    }
                    DropdownMenuItem(text = { Text("Add account") }, onClick = {
                        accountsOpen = false
                        model.addAccount(true)
                    })
                }
            }
            TextButton(onClick = model::signOut, enabled = !model.busy) { Text("Sign out") }
        }
        val name = if (model.library == BrowseLibrary.MOVIES) "Movies" else "Shows"
        Row(Modifier.padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(name, style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.SemiBold)
            Spacer(Modifier.width(12.dp))
            Text("${model.total} titles", color = Secondary, style = MaterialTheme.typography.labelLarge)
        }
        if (model.loadingLibrary || model.busy) {
            LinearProgressIndicator(Modifier.fillMaxWidth().padding(top = 8.dp))
        }
        if (model.titles.isEmpty() && !model.loadingLibrary) {
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("No titles to show", color = Secondary)
                    TextButton(onClick = { model.loadLibrary() }) { Text("Refresh") }
                }
            }
        } else {
            LazyVerticalGrid(
                columns = GridCells.Adaptive(100.dp), state = grid, modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                items(model.titles, key = { "${it.key.origin}:${it.key.id}" }) { title ->
                    Column(Modifier.clip(RoundedCornerShape(8.dp)).clickable(enabled = !model.busy) {
                        model.openFromGrid(title, GridAnchor(grid.firstVisibleItemIndex, grid.firstVisibleItemScrollOffset))
                    }) {
                        Poster(model, title)
                        Spacer(Modifier.height(5.dp))
                        Text(title.name, maxLines = 2, overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.titleSmall)
                        title.year?.let {
                            Text(it.toString(), color = Secondary, style = MaterialTheme.typography.labelMedium)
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
        NavigationBar(containerColor = Panel, windowInsets = WindowInsets(0)) {
            NavigationBarItem(
                selected = model.library == BrowseLibrary.MOVIES, onClick = { model.selectLibrary(BrowseLibrary.MOVIES) },
                icon = { Text("▤", color = if (model.library == BrowseLibrary.MOVIES) Coral else Secondary) },
                label = { Text("Movies") },
            )
            NavigationBarItem(
                selected = model.library == BrowseLibrary.SHOWS, onClick = { model.selectLibrary(BrowseLibrary.SHOWS) },
                icon = { Text("▥", color = if (model.library == BrowseLibrary.SHOWS) Coral else Secondary) },
                label = { Text("Shows") },
            )
            NavigationBarItem(
                selected = false, onClick = model::openDownloads,
                icon = { Text("↓", color = Secondary) }, label = { Text("Downloads") },
            )
        }
    }
}

@Composable
private fun DownloadScreen(model: PhoneModel) {
    Column(Modifier.fillMaxSize().safeDrawingPadding().padding(16.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = { model.selectLibrary(model.library) }) { Text("‹ Back") }
            Spacer(Modifier.weight(1f))
            TextButton(onClick = model::syncDownloads, enabled = !model.busy) { Text("Sync offline progress") }
        }
        Text("Downloads", style = MaterialTheme.typography.headlineMedium)
        model.libraryProfile?.let { Text(it.name, color = Secondary) }
        if (model.savedDownloads.isEmpty()) Text("No saved downloads", color = Secondary)
        androidx.compose.foundation.lazy.LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            items(model.savedDownloads.size) { index ->
                val download = model.savedDownloads[index]
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text(download.title.name, Modifier.weight(1f))
                    when {
                        download.ready -> TextButton(onClick = { model.playDownload(download) }, enabled = !model.busy) {
                            Text(if (download.resumeSeconds > 0.0) "Resume offline at ${clock(download.resumeSeconds)}" else "Play offline")
                        }
                        else -> TextButton(onClick = { model.pauseDownload(download) }, enabled = !model.busy) {
                            Text(if (download.paused) "Resume download" else "Pause download")
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Poster(model: PhoneModel, title: Title) {
    val bitmap by produceState<android.graphics.Bitmap?>(null, title.key) {
        value = model.poster(title)
    }
    Box(
        Modifier.fillMaxWidth().aspectRatio(2f / 3f).clip(RoundedCornerShape(8.dp))
            .background(Brush.verticalGradient(listOf(Raised, Canvas))),
        contentAlignment = Alignment.Center,
    ) {
        val image = bitmap
        if (image != null) {
            Image(image.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        } else {
            Text(title.name, Modifier.padding(12.dp), color = Secondary,
                style = MaterialTheme.typography.titleSmall, maxLines = 3, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun DetailsScreen(model: PhoneModel, details: Details) {
    val title = details.title
    var native by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        TextButton(onClick = model::closeDetails, enabled = !model.busy) { Text("‹ Back") }
        if (model.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.width(104.dp)) { Poster(model, title) }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(title.name, style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
                    Text(listOfNotNull(title.kind, title.year?.toString()).joinToString(" · "), color = Secondary)
                }
            }
            details.overview?.takeIf(String::isNotBlank)?.let { Text(it, color = Secondary) }
            if (title.kind in listOf("Movie", "Episode", "Video")) {
                val chosen = model.selection
                val edition = details.editions.firstOrNull { it.id == chosen.edition } ?: details.editions.firstOrNull()
                val audio = edition?.tracks.orEmpty().filter { it.kind == "Audio" }
                val subtitles = edition?.tracks.orEmpty().filter { it.kind == "Subtitle" }
                val resume = details.resumeSeconds > 0.0
                if (BuildConfig.NATIVE_HDR_PROTOTYPE) {
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Text("Native MediaCodec", Modifier.weight(1f))
                        Switch(checked = native, onCheckedChange = { native = it }, enabled = !model.busy)
                    }
                }
                LightButton(if (resume) "Resume at ${clock(details.resumeSeconds)}" else "Play",
                    enabled = !model.busy) { model.play(false, native) }
                if (resume) OutlinedButton(onClick = { model.play(true, native) }, enabled = !model.busy) {
                    Text("Play from beginning")
                }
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
                Text("Original quality", color = Secondary, style = MaterialTheme.typography.labelLarge)
                TextButton(onClick = model::queueDownload, enabled = !model.busy) { Text("Save offline") }
            } else {
                TextButton(onClick = model::queueDownload, enabled = !model.busy) { Text("Save all offline") }
                if (title.kind == "Series") {
                    Row {
                        TextButton(onClick = { model.setSeriesSync(2) }, enabled = !model.busy) {
                            Text("Keep 2 unwatched episodes")
                        }
                        TextButton(onClick = { model.setSeriesSync(0) }, enabled = !model.busy) {
                            Text("Turn off series sync")
                        }
                    }
                }
                Text(if (details.children.firstOrNull()?.kind == "Season") "Seasons" else "Episodes",
                    style = MaterialTheme.typography.titleLarge)
                if (details.children.isEmpty()) Text("No titles to show", color = Secondary)
                for (child in details.children) {
                    Surface(
                        color = Panel, shape = RoundedCornerShape(8.dp), onClick = { model.open(child) },
                        enabled = !model.busy, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                    ) { Text(child.name, Modifier.padding(14.dp)) }
                }
            }
        }
    }
}

@Composable
private fun LightButton(text: String, enabled: Boolean, click: () -> Unit) {
    Button(
        onClick = click, enabled = enabled, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
        colors = ButtonDefaults.buttonColors(containerColor = Color.White, contentColor = Canvas),
    ) { Text(text, fontWeight = FontWeight.SemiBold) }
}

@Composable
private fun Choice(label: String, selected: String, options: List<String>, enabled: Boolean, choose: (Int) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { open = true }, enabled = enabled,
            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
            Text(label, Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurface)
            Text(selected, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEachIndexed { i, option ->
                DropdownMenuItem(text = { Text(option) }, onClick = { open = false; choose(i) })
            }
        }
    }
}

private fun clock(seconds: Double): String {
    val time = seconds.toInt().coerceAtLeast(0)
    return if (time >= 3600) String.format(Locale.ROOT, "%d:%02d:%02d", time / 3600, time / 60 % 60, time % 60)
    else String.format(Locale.ROOT, "%d:%02d", time / 60, time % 60)
}

@Composable
private fun VideoScreen(model: PhoneModel, title: Title) {
    val status = model.status
    var controls by rememberSaveable { mutableStateOf(true) }
    var dragPosition by remember { mutableStateOf<Float?>(null) }
    var aspect by remember { mutableStateOf<Float?>(null) }
    val view = LocalView.current
    val displayHdr10Plus = if (model.nativePlayback) supportsHdr10Plus(view.display) else false
    LaunchedEffect(controls) { model.controls(controls) }
    LaunchedEffect(status?.videoAspect) {
        status?.videoAspect?.takeIf { it.isFinite() && it > 0.0 }?.let { aspect = it.toFloat() }
    }
    BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black)) {
        val ratio = aspect
        val surfaceBounds = if (model.nativePlayback && ratio != null && maxHeight > 0.dp) {
            val width = minOf(maxWidth, maxHeight * ratio)
            Modifier.align(Alignment.Center).size(width, width / ratio)
        } else Modifier.fillMaxSize()
        AndroidView(
            factory = { context ->
                FrameLayout(context).apply {
                    fun addSurface(subtitle: Boolean) {
                        addView(SurfaceView(context).apply {
                            if (subtitle) {
                                setZOrderMediaOverlay(true)
                                holder.setFormat(PixelFormat.TRANSLUCENT)
                                importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
                            }
                            holder.addCallback(object : SurfaceHolder.Callback {
                                private var token = 0L

                                override fun surfaceCreated(holder: SurfaceHolder) {
                                    token = NativeSurface.retain(holder.surface)
                                }

                                override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                                    if (token != 0L) model.resized(Output(token, width, height), subtitle)
                                }

                                override fun surfaceDestroyed(holder: SurfaceHolder) {
                                    if (token != 0L) model.surfaceDestroyed(token)
                                    token = 0L
                                }
                            })
                        }, FrameLayout.LayoutParams(-1, -1))
                    }
                    addSurface(false)
                    if (model.nativePlayback) addSurface(true)
                }
            },
            modifier = surfaceBounds,
            update = { view -> view.keepScreenOn = status?.paused == false },
        )
        Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { controls = !controls } })
        if (status?.playing != true) CircularProgressIndicator(Modifier.align(Alignment.Center))
        if (controls) {
            Row(
                Modifier.align(Alignment.TopCenter).fillMaxWidth()
                    .background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.88f), Color.Transparent)))
                    .windowInsetsPadding(WindowInsets.displayCutout).padding(horizontal = 12.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(onClick = { model.stop() }) { Text("‹ Back") }
                Column(Modifier.weight(1f)) {
                    Text(title.name, color = Color.White, maxLines = 1,
                        overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleLarge)
                    if (model.nativePlayback) {
                        val route = status?.videoOutput ?: "starting"
                        val decoder = status?.hardwareDecoder ?: "pending"
                        val transfer = status?.sourceTransfer ?: "unknown"
                        val display = if (displayHdr10Plus) "HDR10+ advertised" else "HDR10+ unavailable"
                        Text("$route · $decoder · Source $transfer · Display $display",
                            color = Color.White, style = MaterialTheme.typography.labelMedium)
                    }
                }
                if (model.playbackTracks.audio.size > 1) {
                    var menuOpen by remember { mutableStateOf(false) }
                    Box {
                        TextButton(onClick = { menuOpen = true }, enabled = status?.playing == true) {
                            Text("Audio: ${status?.audioLabel ?: "Default"}")
                        }
                        DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                            for (track in model.playbackTracks.audio) {
                                DropdownMenuItem(text = { Text(track.name) }, onClick = {
                                    menuOpen = false
                                    model.chooseAudio(track)
                                })
                            }
                        }
                    }
                }
                if (model.playbackTracks.subtitles.isNotEmpty() || model.nativePlayback ||
                    (status != null && status.subtitleLabel != "Off")
                ) {
                    var menuOpen by remember { mutableStateOf(false) }
                    Box {
                        TextButton(onClick = { menuOpen = true }, enabled = status?.playing == true) {
                            Text("Captions: ${status?.subtitleLabel ?: "Initial track"}")
                        }
                        DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                            DropdownMenuItem(text = { Text("Off") }, onClick = {
                                menuOpen = false
                                model.chooseEmbeddedSubtitle(null)
                            })
                            for (track in model.playbackTracks.subtitles) {
                                DropdownMenuItem(text = { Text(track.name) }, onClick = {
                                    menuOpen = false
                                    model.chooseEmbeddedSubtitle(track)
                                })
                            }
                        }
                    }
                }
                TextButton(onClick = model::sleepAtEnd, enabled = status?.playing == true) {
                    Text(if (status?.sleepAtEnd == true) "Sleep at end on" else "Sleep at end")
                }
                TextButton(onClick = { controls = false }) { Text("Hide controls") }
            }
            if (status?.offerNext == true) {
                Row(Modifier.align(Alignment.CenterEnd).padding(16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilledTonalButton(onClick = model::watchCredits) { Text("Watch credits") }
                    Button(onClick = model::playNext) { Text("Next episode") }
                }
            }
            Column(
                Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                    .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.92f))))
                    .windowInsetsPadding(WindowInsets.displayCutout).padding(horizontal = 24.dp, vertical = 8.dp),
            ) {
                val duration = status?.duration?.toFloat()?.coerceAtLeast(0f) ?: 0f
                val position = dragPosition ?: (status?.position?.toFloat() ?: 0f)
                Slider(
                    value = position.coerceIn(0f, duration.coerceAtLeast(1f)), enabled = duration > 0f,
                    valueRange = 0f..duration.coerceAtLeast(1f), onValueChange = { dragPosition = it },
                    onValueChangeFinished = { dragPosition?.let { model.seek(it.toDouble()) }; dragPosition = null },
                )
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text(clock(position.toDouble()), color = Color.White)
                    Spacer(Modifier.weight(1f))
                    TextButton(onClick = { model.seek((status?.position ?: 0.0) - 10) }) { Text("‹ 10 s") }
                    FilledTonalButton(onClick = model::pause, enabled = status?.playing == true) {
                        Text(if (status?.paused == true) "Play" else "Pause")
                    }
                    TextButton(onClick = { model.seek((status?.position ?: 0.0) + 10) }) { Text("10 s ›") }
                    Spacer(Modifier.weight(1f))
                    Text(clock(duration.toDouble()), color = Color.White)
                }
            }
        }
    }
}

@Suppress("DEPRECATION")
private fun supportsHdr10Plus(display: Display?): Boolean {
    val types = if (android.os.Build.VERSION.SDK_INT >= 34) display?.mode?.supportedHdrTypes
        else display?.hdrCapabilities?.supportedHdrTypes
    return types?.contains(Display.HdrCapabilities.HDR_TYPE_HDR10_PLUS) == true
}
