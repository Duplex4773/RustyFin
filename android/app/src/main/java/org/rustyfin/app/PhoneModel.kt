package org.rustyfin.app

import android.app.Application
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.SystemClock
import android.os.Handler
import android.os.Looper
import android.view.PixelCopy
import android.net.Uri
import android.graphics.Canvas
import android.graphics.Rect
import android.view.Surface
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import org.rustyfin.bridge.BridgeException
import org.rustyfin.bridge.Client
import org.rustyfin.bridge.ConnectionState
import org.rustyfin.bridge.Details
import org.rustyfin.bridge.DownloadKey
import org.rustyfin.bridge.DownloadOption
import org.rustyfin.bridge.DownloadRendition
import org.rustyfin.bridge.HomeRow
import org.rustyfin.bridge.LibraryFilter
import org.rustyfin.bridge.LibrarySort
import org.rustyfin.bridge.PlaybackInfo
import org.rustyfin.bridge.PictureFraming
import org.rustyfin.bridge.PlaybackOptions
import org.rustyfin.bridge.PlaybackTracks
import org.rustyfin.bridge.Track
import org.rustyfin.bridge.BrowseLibrary
import org.rustyfin.bridge.Player
import org.rustyfin.bridge.PlayerStatus
import org.rustyfin.bridge.Prepared
import org.rustyfin.bridge.Profile
import org.rustyfin.bridge.DownloadLibrarySnapshot
import org.rustyfin.bridge.SavedDownload
import org.rustyfin.bridge.Selection
import org.rustyfin.bridge.SeriesDownloads
import org.rustyfin.bridge.StreamPreference
import org.rustyfin.bridge.ThemePlayback
import org.rustyfin.bridge.Title
import org.rustyfin.bridge.TitleKey
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.coroutines.resume

internal object NativeSurface {
    init {
        System.loadLibrary("rustyfin_android")
    }

    external fun configure(context: Context): Boolean
    external fun nativeHdrAvailable(): Boolean
    external fun retain(surface: Surface): Long
    external fun release(token: Long)
}

internal data class Output(val token: Long, val width: Int, val height: Int, val surface: Surface? = null)
internal data class GridAnchor(val index: Int, val offset: Int)
internal enum class DownloadSection { LIBRARY, ACTIVITY }
internal data class TransferActivity(
    val key: DownloadKey,
    val received: Long,
    val total: Long?,
    val bytesPerSecond: Long?,
)

internal enum class SleepTimer(val label: String, val minutes: Int = 0) {
    OFF("Off"),
    END("End of title"),
    FIFTEEN("15 minutes", 15),
    THIRTY("30 minutes", 30),
    HOUR("1 hour", 60),
}

@OptIn(ExperimentalCoroutinesApi::class)
internal class PhoneModel(private val app: Application) : AndroidViewModel(app) {
    private class PendingSeek(val position: Double, val expiresAt: Long)

    private val io = Dispatchers.IO.limitedParallelism(1)
    private val localDownloads = Dispatchers.IO.limitedParallelism(1)
    private val catalogCacheIo = Dispatchers.IO.limitedParallelism(1)
    private val runtime = app as RustyFinApplication
    private val downloadMaintenance = runtime.downloadMaintenance
    private val previews = Dispatchers.IO.limitedParallelism(1)
    private val playerIo = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
    private lateinit var client: Client
    private val credentials = runtime.credentials
    private val playbackPreferences = app.getSharedPreferences("device-playback", Context.MODE_PRIVATE)
    @Volatile private var player: Player? = null
    private var output: Output? = null
    private var subtitleOutput: Output? = null
    private var framingChange: Job? = null
    private var nativeDefaultCrop = false
    private var capturedFrame: Bitmap? = null
    private var capturingFrame = false
    @Volatile private var detailTheme: ThemePlayback? = null
    private var detailThemeGeneration = 0
    private var detailThemeHasSong = false
    private var active by mutableStateOf(false)
    val inForeground get() = active
    private val cardIo = Dispatchers.IO.limitedParallelism(3)
    private val summaries = android.util.LruCache<TitleKey, org.rustyfin.bridge.CardSummary>(96)
    var artworkRevision by mutableStateOf(0)
        private set
    private data class ArtKey(val key: TitleKey, val kind: String)
    private val artwork = object : android.util.LruCache<ArtKey, Bitmap>(24 * 1024 * 1024) {
        override fun sizeOf(key: ArtKey, value: Bitmap) = value.allocationByteCount
    }

    private fun refreshCards() {
        artworkRevision++
        summaries.evictAll()
        artwork.evictAll()
    }

    suspend fun summary(title: Title, local: Boolean): org.rustyfin.bridge.CardSummary? {
        val revision = artworkRevision
        if (!local) summaries.get(title.key)?.let { return it }
        val result = withContext(cardIo) { client.cardSummary(title.key, local) }
        if (!local && revision == artworkRevision && result != null) summaries.put(title.key, result)
        return result
    }

    fun reconnect() {
        val origin = libraryProfile?.key ?: return
        lastConnectionProbe.remove(origin)
        viewModelScope.launch {
            refreshLibraryConnection()
            if (libraryProfile?.key == origin && libraryOffline) {
                error = if (libraryNeedsSignIn) "Sign in again to reconnect." else "Still offline. Check your connection and try again."
            }
        }
    }

    private var hasAudioFocus = false
    private val audio = app.getSystemService(AudioManager::class.java)
    private val audioFocus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build())
        .setWillPauseWhenDucked(true)
        .setOnAudioFocusChangeListener { change ->
            hasAudioFocus = change == AudioManager.AUDIOFOCUS_GAIN
            updatePlaybackFocus()
        }.build()
    private var polling: Job? = null
    private var episodeLoad: Job? = null
    private var sleepJob: Job? = null
    private var sleepDeadline = 0L
    private var pairing: Job? = null
    private var pairingAttempt = 0uL
    private val detailParents = ArrayDeque<Details>()
    // Selection belongs to an open Details entry. Keep it while another title is
    // on top and while the Activity is replaced, but discard it when leaving.
    private val selectedChildren = androidx.compose.runtime.mutableStateMapOf<TitleKey, String>()
    fun selectedChild(parent: TitleKey) = selectedChildren[parent]
    fun selectChild(parent: TitleKey, child: Title) {
        if (child.key.origin == parent.origin) selectedChildren[parent] = child.key.id
    }
    val detailDepth: Int get() = detailParents.size
    private var libraryGeneration = 0
    private var openedFrom: GridAnchor? = null
    private var playingOffline = false
    var playbackDisplay: android.view.Display? = null
    private var preferNativePlayback: Boolean? = null
    private var maintenanceWorker: Job? = null
    private var catalogWarmup: Job? = null
    private var refreshDownloadsJob: Job? = null
    private val lastConnectionProbe = mutableMapOf<String, Long>()
    private var connectionGeneration = 0
    private var signInRequired by mutableStateOf(emptySet<String>())
    var reauthenticating by mutableStateOf<Profile?>(null)
        private set
    val libraryNeedsSignIn: Boolean get() = libraryProfile?.key in signInRequired
    private val checkedConnections = mutableSetOf<String>()
    private var offlineAccounts by mutableStateOf(emptySet<String>())
    private val mediaSession = MediaSession(app, "RustyFin").apply {
        setCallback(object : MediaSession.Callback() {
            override fun onPlay() = playerCommand { setPaused(false) }
            override fun onPause() = playerCommand { setPaused(true) }
            override fun onStop() = stop()
            override fun onSeekTo(pos: Long) = seek(pos / 1000.0)
            override fun onSkipToNext() = playNext()
            override fun onSkipToPrevious() = playPrevious()
        })
    }
    private val noisyOutput = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                playerCommand { setPaused(true) }
            }
        }
    }

    var ready by mutableStateOf(false)
        private set
    var profile by mutableStateOf<Profile?>(null)
        private set
    var profiles by mutableStateOf<List<Profile>>(emptyList())
        private set
    var libraryProfile by mutableStateOf<Profile?>(null)
        private set
    var addingAccount by mutableStateOf(false)
        private set
    var downloadsVisible by mutableStateOf(false)
        private set
    var downloadSection by mutableStateOf(DownloadSection.ACTIVITY)
        private set
    var downloadLibrary by mutableStateOf(DownloadLibrarySnapshot(emptyList(), emptyList()))
        private set
    val savedDownloads: List<SavedDownload> get() = downloadLibrary.downloads
    var transferActivity by mutableStateOf<TransferActivity?>(null)
        private set
    val libraryOffline: Boolean get() = libraryProfile?.key in offlineAccounts
    var code by mutableStateOf<String?>(null)
        private set
    var library by mutableStateOf(BrowseLibrary.MOVIES)
        private set
    var tab by mutableStateOf(HomeTab.DISCOVER)
        private set
    var destination by mutableStateOf(BrowserDestination.HOME)
        private set
    var openShelf by mutableStateOf<HomeRow?>(null)
        private set
    var libraryFilter by mutableStateOf(LibraryFilter.ALL)
        private set
    var librarySort by mutableStateOf(LibrarySort.TITLE)
        private set
    var titles by mutableStateOf<List<Title>>(emptyList())
        private set
    var total by mutableStateOf(0)
        private set
    var details by mutableStateOf<Details?>(null)
        private set
    var selection by mutableStateOf(Selection(null, null, null))
        private set
    var playingTitle by mutableStateOf<Title?>(null)
        private set
    var status by mutableStateOf<PlayerStatus?>(null)
        private set
    private var pendingSeek by mutableStateOf<PendingSeek?>(null)
    val timelinePosition: Double get() = pendingSeek?.position ?: status?.position ?: 0.0
    var nativePlayback by mutableStateOf(false)
        private set
    var videoDecodeMode by mutableStateOf(VideoDecodeMode.read(playbackPreferences))
        private set
    var defaultPictureFraming by mutableStateOf(
        PictureFraming.entries.firstOrNull {
            it.name == playbackPreferences.getString("default-picture-framing", null)
        } ?: PictureFraming.FIT
    )
        private set
    var detailBackdropGeneration by mutableStateOf<Int?>(null)
        private set
    var playbackTracks by mutableStateOf(PlaybackTracks(emptyList(), emptyList()))
        private set
    var playbackInfo by mutableStateOf<PlaybackInfo?>(null)
        private set
    var playbackEpisodes by mutableStateOf<List<Title>?>(null)
        private set
    var sleepTimer by mutableStateOf(SleepTimer.OFF)
        private set
    var busy by mutableStateOf(false)
        private set
    var loadingLibrary by mutableStateOf(false)
        private set
    var restoreGrid by mutableStateOf<GridAnchor?>(null)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    val destinations = DestinationModel(viewModelScope, { client }, { libraryProfile }, { profiles },
        io, credentials, app.contentResolver)
    val cast = CastSender(app, viewModelScope) { error = it }

    init {
        ContextCompat.registerReceiver(app, noisyOutput,
            IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), ContextCompat.RECEIVER_NOT_EXPORTED)
        viewModelScope.launch { runtime.downloadWork.activity.collect { transferActivity = it } }
        viewModelScope.launch {
            runtime.downloadWork.changes.collect { if (::client.isInitialized) refreshDownloads() }
        }
        viewModelScope.launch {
            try {
                client = runtime.openClient()
                profile = withContext(io) { client.profiles().firstOrNull() }
                if (profile != null) refreshProfiles()
            } catch (e: Exception) {
                showError(e)
            } finally {
                ready = true
            }
            if (profile != null) {
                destinations.profileChanged()
                refreshDownloads()
                scheduleDownloads()
            }
        }
    }

    fun signIn(server: String, user: String, password: String) {
        cancelPairing()
        request {
            val owner = reauthenticating
            signedIn(withContext(io) {
                if (owner == null) client.signIn(server, user, password)
                else client.reauthenticate(owner.key, user, password)
            })
        }
    }

    fun quickConnect(server: String) {
        cancelPairing()
        val attempt = pairingAttempt
        request {
            val owner = reauthenticating
            val visibleCode = withContext(io) {
                if (owner == null) client.beginPairing(server, attempt)
                else client.beginReauthenticationPairing(owner.key, attempt)
            }
            if (attempt != pairingAttempt || visibleCode == null) return@request
            code = visibleCode
            val interval = client.pairingPollIntervalMs().toLong()
            pairing = viewModelScope.launch {
                try {
                    while (attempt == pairingAttempt) {
                        delay(interval)
                        val restored = withContext(io) { client.claimPairing(attempt) }
                        if (attempt != pairingAttempt) return@launch
                        if (restored != null) {
                            signedIn(restored)
                            return@launch
                        }
                    }
                } catch (error: Exception) {
                    if (attempt == pairingAttempt) showError(error)
                } finally {
                    if (attempt == pairingAttempt) {
                        code = null
                        pairing = null
                    }
                }
            }
        }
    }

    fun cancelPairing() {
        pairing?.cancel()
        pairing = null
        if (::client.isInitialized) pairingAttempt = client.cancelPairing()
        code = null
    }

    fun addAccount(value: Boolean) {
        cancelPairing()
        reauthenticating = null
        addingAccount = value
    }

    fun reauthenticateLibrary() {
        val owner = libraryProfile ?: return
        cancelPairing()
        reauthenticating = owner
        addingAccount = true
    }

    private suspend fun refreshProfiles() {
        profiles = withContext(io) { client.profiles() }
        libraryProfile = profiles.firstOrNull { it.key == libraryProfile?.key } ?: profile
    }

    private suspend fun signedIn(connected: Profile) {
        if (profile == null || profile?.key == connected.key) profile = connected
        refreshProfiles()
        val recovering = reauthenticating != null
        reauthenticating = null
        addingAccount = false
        connectionGeneration++
        lastConnectionProbe.remove(connected.key)
        signInRequired = signInRequired - connected.key
        markOffline(connected.key, false)
        if (recovering && libraryProfile?.key == connected.key) {
            refreshDownloads()
            refreshOpenDetails(connected.key, false)
            if (destination == BrowserDestination.HOME && !downloadsVisible) {
                if (tab == HomeTab.DISCOVER) destinations.loadDiscover(force = true) else loadLibrary()
            }
        } else {
            browse(connected)
        }
        scheduleDownloads()
    }

    fun browse(owner: Profile) {
        val changed = libraryProfile?.key != owner.key
        libraryProfile = owner
        if (changed) {
            refreshCards()
            connectionGeneration++
            lastConnectionProbe.remove(owner.key)
            libraryGeneration++
            loadingLibrary = false
            catalogWarmup?.cancel()
            destinations.profileChanged()
        } else {
            destinations.invalidateHome()
            if (destinations.settings == null) destinations.loadSettings()
        }
        downloadLibrary = DownloadLibrarySnapshot(emptyList(), emptyList())
        openedFrom = null
        restoreGrid = null
        titles = emptyList()
        total = 0
        refreshDownloads()
        when {
            downloadsVisible -> Unit
            destination == BrowserDestination.HOME && tab == HomeTab.DISCOVER -> {
                if (!libraryOffline) destinations.loadDiscover()
            }
            destination == BrowserDestination.HOME -> loadLibrary()
            else -> Unit
        }
    }

    fun makeActive(owner: Profile) = request {
        profile = withContext(io) { client.makeActive(owner.key) }
        refreshProfiles()
        browse(owner)
    }

    fun signOut() {
        cancelPairing()
        request {
            catalogWarmup?.cancel()
            cast.disconnect()
            runtime.downloadWork.active?.pauseTransfer()
            app.stopService(Intent(app, DownloadService::class.java))
            withContext(io) { client.signOut() }
            libraryGeneration++
            profile = null
            profiles = emptyList()
            libraryProfile = null
            refreshCards()
            destinations.reset()
            destination = BrowserDestination.HOME
            tab = HomeTab.DISCOVER
            library = BrowseLibrary.MOVIES
            downloadsVisible = false
            downloadLibrary = DownloadLibrarySnapshot(emptyList(), emptyList())
            offlineAccounts = emptySet()
            checkedConnections.clear()
            signInRequired = emptySet()
            connectionGeneration++
            lastConnectionProbe.clear()
            details = null
            titles = emptyList()
            total = 0
            detailParents.clear()
            selectedChildren.clear()
        }
    }

    fun selectLibrary(value: BrowseLibrary) {
        val chosen = when (value) {
            BrowseLibrary.MOVIES -> HomeTab.MOVIES
            BrowseLibrary.SHOWS -> HomeTab.SHOWS
            BrowseLibrary.COLLECTIONS -> HomeTab.COLLECTIONS
        }
        val wasLibrary = destination == BrowserDestination.HOME && tab == chosen && !downloadsVisible
        destination = BrowserDestination.HOME
        tab = chosen
        if (!wasLibrary || library != value) {
            downloadsVisible = false
            library = value
            openedFrom = null
            restoreGrid = null
            titles = emptyList()
            total = 0
            loadLibrary()
        }
    }

    fun openDiscover() {
        downloadsVisible = false
        tab = HomeTab.DISCOVER
        destination = BrowserDestination.HOME
        if (!libraryOffline) destinations.loadDiscover()
    }

    fun openSearch() {
        downloadsVisible = false
        destination = BrowserDestination.SEARCH
        destinations.readSearchHistory()
    }

    fun openSettings() {
        downloadsVisible = false
        destination = BrowserDestination.SETTINGS
        destinations.loadSettings()
    }

    fun showShelf(row: HomeRow) {
        openShelf = row
        destination = BrowserDestination.SHELF
    }

    fun closeDestination() {
        if (downloadsVisible) {
            downloadsVisible = false
            return
        }
        destination = BrowserDestination.HOME
        openShelf = null
        if (tab == HomeTab.DISCOVER) {
            if (!libraryOffline) destinations.loadDiscover()
        }
        else if (titles.isEmpty()) loadLibrary()
    }

    fun chooseLibraryQuery(filter: LibraryFilter = libraryFilter, sort: LibrarySort = librarySort) {
        if (filter == libraryFilter && sort == librarySort) return
        libraryFilter = filter
        librarySort = sort
        titles = emptyList()
        total = 0
        openedFrom = null
        restoreGrid = null
        loadLibrary()
    }

    fun loadLibrary(more: Boolean = false, retry: Boolean = false) {
        if (profile == null || more && (loadingLibrary || titles.size >= total)) return
        if (retry) refreshCards()
        val generation = ++libraryGeneration
        val chosen = library
        val origin = libraryProfile?.key
        val filter = libraryFilter
        val sort = librarySort
        val offset = if (more) titles.size else 0
        val offline = libraryOffline && !retry
        loadingLibrary = true
        error = null
        viewModelScope.launch {
            try {
                val page = withContext(if (offline) localDownloads else io) {
                    client.catalog(chosen, offset.toUInt(), origin, filter, sort, offline)
                }
                if (generation == libraryGeneration) {
                    origin?.let { markOffline(it, page.offline) }
                    titles = if (more) (titles + page.titles).distinctBy { it.key } else page.titles
                    total = page.total.toInt()
                }
            } catch (e: Exception) {
                if (generation == libraryGeneration) showError(e)
            } finally {
                if (generation == libraryGeneration) loadingLibrary = false
            }
        }
    }

    fun downloadedCopy(title: Title): SavedDownload? = savedDownloads.firstOrNull { download ->
        download.ready && download.key.origin == title.key.origin && when (title.kind) {
            "Series" -> download.seriesId == title.key.id
            "Season" -> download.seasonId == title.key.id
            else -> download.title.key == title.key
        }
    }

    suspend fun poster(title: Title, wide: Boolean = false, localOnly: Boolean = false, logo: Boolean = false): Bitmap? {
        val backdrop = wide && title.hasBackdrop
        if (if (logo) !title.hasLogo else !title.hasArtwork && !backdrop) return null
        val key = ArtKey(title.key, when { logo -> "logo"; backdrop -> "backdrop"; else -> "poster" })
        artwork.get(key)?.let { return it }
        val revision = artworkRevision
        val image = withContext(Dispatchers.IO) {
            val bytes = if (logo) client.logo(title.key, localOnly) else client.artwork(title.key, backdrop, localOnly)
            bytes?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
        }
        if (image != null && revision == artworkRevision) artwork.put(key, image)
        return image
    }

    suspend fun artworkPalette(image: Bitmap, fallbackArgb: Int): org.rustyfin.bridge.DetailsPalette? =
        withContext(Dispatchers.Default) {
            // getPixels returns unpremultiplied sRGB ARGB colour ints, including for wide-gamut bitmaps.
            val sample = Bitmap.createScaledBitmap(image, 64, 64, true)
            val pixels = IntArray(sample.width * sample.height)
            try {
                sample.getPixels(pixels, 0, sample.width, 0, 0, sample.width, sample.height)
                val rgba = ByteArray(pixels.size * 4)
                pixels.forEachIndexed { pixel, argb ->
                    val offset = pixel * 4
                    rgba[offset] = (argb ushr 16).toByte()
                    rgba[offset + 1] = (argb ushr 8).toByte()
                    rgba[offset + 2] = argb.toByte()
                    rgba[offset + 3] = (argb ushr 24).toByte()
                }
                org.rustyfin.bridge.detailsPalette(rgba, sample.width.toUInt(), sample.height.toUInt(),
                    fallbackArgb.toUInt())
            } finally {
                if (sample !== image) sample.recycle()
            }
        }

    suspend fun portrait(key: TitleKey): Bitmap? = withContext(io) {
        client.artwork(key, false, false)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
    }

    suspend fun chapterArtwork(key: TitleKey, index: UInt, edition: String?, localOnly: Boolean): Bitmap? = withContext(io) {
        client.chapterArtwork(key, index, edition, localOnly)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
    }

    fun setHiddenPreviews(key: TitleKey, enabled: Boolean) = request {
        withContext(io) { client.updatePhoneSettings(key.origin, org.rustyfin.bridge.SettingsChange.HideUnwatchedPreviews(enabled)) }
        details?.takeIf { it.title.key == key }?.let { details = it.copy(hideUnwatchedPreviews = enabled) }
        for (index in detailParents.indices) {
            val parent = detailParents[index]
            if (parent.title.key.origin == key.origin) detailParents[index] = parent.copy(hideUnwatchedPreviews = enabled)
        }
    }

    suspend fun downloadPoster(download: SavedDownload): Bitmap? = withContext(Dispatchers.IO) {
        client.downloadedArtwork(download.key)?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }
    }

    suspend fun seasonPreview(key: TitleKey, parent: TitleKey, offline: Boolean): Details =
        withContext(if (offline) localDownloads else io) { client.childDetails(key, offline, null, parent) }

    suspend fun similarTitles(key: TitleKey): List<Title> =
        withContext(Dispatchers.IO) { client.similarTitles(key) }

    fun rate(detailsToRate: Details, up: Boolean) = request {
        val key = detailsToRate.title.key
        val likes = up.takeUnless { it == detailsToRate.personalRating }
        withContext(io) { client.setPersonalRating(key, likes) }
        details?.takeIf { it.title.key == key }?.let { details = it.copy(personalRating = likes) }
        destinations.loadDiscover(force = true)
    }

    fun open(title: Title) = open(title.key)

    fun open(key: TitleKey) = request {
        if (destination == BrowserDestination.SEARCH) destinations.rememberQuery()
        val offline = key.origin in offlineAccounts
        val parent = details?.title?.key
        val next = withContext(if (offline) localDownloads else io) { client.childDetails(key, offline, null, parent) }
        markOffline(key.origin, next.offline)
        details?.let(detailParents::addLast)
        showDetails(next)
    }

    fun openFromGrid(title: Title, anchor: GridAnchor) {
        openedFrom = anchor
        open(title)
    }

    fun gridRestored() { restoreGrid = null }

    private fun showDetails(next: Details) {
        details = next
        selection = next.selection
    }

    fun closeDetails() {
        details?.let { selectedChildren.remove(it.title.key) }
        val previous = detailParents.removeLastOrNull()
        if (previous == null) details = null else showDetails(previous)
    }

    suspend fun showDetailTheme(key: TitleKey) {
        val generation = ++detailThemeGeneration
        val theme = try {
            withContext(io) { client.prepareDetailTheme(key) } ?: return
        } catch (_: BridgeException) {
            return
        }
        try {
            if (generation != detailThemeGeneration || details?.title?.key != key || cast.routeSelected) return
            detailTheme = theme
            detailThemeHasSong = theme.hasSong()
            if (detailThemeHasSong) requestPlaybackFocus()
            if (theme.hasBackdrop()) detailBackdropGeneration = generation
            while (detailTheme === theme) {
                val videoActive = active && player == null && !cast.routeSelected
                val songActive = videoActive && hasAudioFocus
                val backdropAvailable = withContext(playerIo) {
                    if (detailTheme !== theme || !NativeSurface.configure(app)) false
                    else {
                        theme.poll(videoActive, songActive)
                        theme.hasBackdrop()
                    }
                }
                if (!backdropAvailable && detailBackdropGeneration == generation) detailBackdropGeneration = null
                delay(250)
            }
        } finally {
            if (detailTheme === theme) clearDetailTheme()
            withContext(NonCancellable + playerIo) { theme.close() }
        }
    }

    fun attachDetailBackdrop(generation: Int, value: Output) {
        val theme = detailTheme ?: return
        if (detailBackdropGeneration != generation) return
        val hardware = videoDecodeMode == VideoDecodeMode.HARDWARE
        viewModelScope.launch {
            try {
                withContext(playerIo) {
                    if (detailTheme === theme && NativeSurface.configure(app)) {
                        theme.attachBackdrop(value.token.toULong(), value.width.toUInt(), value.height.toUInt(), hardware)
                    }
                }
            } catch (_: BridgeException) {
                if (detailBackdropGeneration == generation) detailBackdropGeneration = null
            }
        }
    }

    fun detachDetailBackdrop(generation: Int, token: Long) {
        val theme = detailTheme ?: return
        if (detailBackdropGeneration != generation) return
        viewModelScope.launch {
            withContext(playerIo) {
                if (detailTheme === theme) theme.detachBackdrop(token.toULong())
            }
        }
    }

    private fun clearDetailTheme() {
        detailTheme = null
        detailBackdropGeneration = null
        if (detailThemeHasSong && player == null) abandonPlaybackFocus()
        detailThemeHasSong = false
    }

    private suspend fun stopDetailTheme() {
        ++detailThemeGeneration
        val theme = detailTheme ?: return
        withContext(playerIo) { theme.stop() }
        if (detailTheme === theme) clearDetailTheme()
    }

    fun choose(value: Selection) {
        selection = value
    }

    fun chooseVideoDecodeMode(mode: VideoDecodeMode) {
        playbackPreferences.edit().putString(VideoDecodeMode.KEY, mode.name).apply()
        videoDecodeMode = mode
    }

    fun chooseDefaultPictureFraming(framing: PictureFraming) {
        playbackPreferences.edit().putString("default-picture-framing", framing.name).apply()
        defaultPictureFraming = framing
    }

    suspend fun canUseNativeHdr(): Boolean = withContext(playerIo) {
        NativeSurface.configure(app) && NativeSurface.nativeHdrAvailable()
    }

    fun play(fromBeginning: Boolean, native: Boolean? = null, chapter: UInt? = null) {
        val detail = details ?: return
        val title = detail.title
        val choice = selection.takeUnless { it == detail.selection }
        request {
            playOnline(title, fromBeginning, choice, native, useSavedCopy = detail.offline, chapter = chapter)
        }
    }

    fun playDownload(download: SavedDownload) = request {
        if (cast.routeSelected) throw BridgeException.Failed("Disconnect Cast to play the file saved on this phone.")
        val prepared = withContext(localDownloads) { client.prepareDownload(download.key) }
        startPlayer(prepared, download.title, native = false, offline = true)
        pollPlayback()
    }

    fun resumeFromDiscover(title: Title) = request {
        playOnline(title, false, null, native = null)
    }

    fun playSeriesEpisode(episode: Title) = request {
        playOnline(episode, false, null, native = null, useSavedCopy = details?.offline == true)
    }

    fun playCollection(titles: List<Title>) = request {
        if (cast.routeSelected) throw BridgeException.Failed("Disconnect Cast to play the collection queue.")
        val first = titles.firstOrNull() ?: return@request
        playOnline(first, false, null, native = null, queue = titles.drop(1), useSavedCopy = details?.offline == true)
    }

    private suspend fun playOnline(
        title: Title, fromBeginning: Boolean, choice: Selection?, native: Boolean?,
        queue: List<Title> = emptyList(),
        useSavedCopy: Boolean = false,
        chapter: UInt? = null,
    ) {
        val knownOffline = useSavedCopy || title.key.origin in offlineAccounts
        if (cast.routeSelected) {
            if (knownOffline) throw BridgeException.Failed("Disconnect Cast to play a saved file on this phone.")
            val receiver = cast.receiver()
            stopDetailTheme()
            val prepared = withContext(io) { client.prepareCast(title.key, fromBeginning, choice, chapter) }
            cast.play(receiver, title, prepared)
        } else {
            val beforeProbe = title.key.origin !in checkedConnections && downloadedCopy(title) != null
            val useLocal = knownOffline || beforeProbe
            val (prepared, localTitle) = withContext(if (useLocal) localDownloads else io) {
                val resolved = client.prepare(title.key, fromBeginning, choice, useLocal)
                resolved to resolved.downloadedTitle()
            }
            if (!beforeProbe && !useSavedCopy) markOffline(title.key.origin, localTitle != null)
            startPlayer(prepared, localTitle ?: title, native,
                offline = localTitle != null, queue = queue, chapter = chapter)
            pollPlayback()
        }
    }

    fun toggleWatched(title: Title) = request {
        val choice = selection
        val updated = withContext(io) {
            client.setWatched(title.key, !title.watched)
            client.details(title.key, false, choice)
        }
        if (details?.title?.key == title.key) details = updated
        titles = titles.map { if (it.key == title.key) updated.title else it }
        destinations.loadDiscover(force = true)
    }

    fun favourite(title: Title) = request {
        val enabled = !title.favourite
        withContext(io) { client.setFavourite(title.key, enabled) }
        details?.takeIf { it.title.key == title.key }?.let {
            details = it.copy(title = it.title.copy(favourite = enabled))
        }
        titles = titles.map { if (it.key == title.key) it.copy(favourite = enabled) else it }
        destinations.favouriteChanged(title.key, enabled)
    }

    private suspend fun startPlayer(
        prepared: Prepared, title: Title, native: Boolean?, offline: Boolean,
        transition: PlayerStatus? = null,
        queue: List<Title> = emptyList(),
        chapter: UInt? = null,
    ) {
        stopDetailTheme()
        val expected = player
        val hardware = videoDecodeMode == VideoDecodeMode.HARDWARE
        val display = playbackDisplay
        val framing = defaultPictureFraming
        val (current, info, tracks) = try {
            withContext(playerIo) {
                if (!NativeSurface.configure(app)) {
                    throw BridgeException.Failed("Android could not initialize the native media libraries.")
                }
                val useNative = !offline && hardware && native != false &&
                    NativeSurface.nativeHdrAvailable() &&
                    ((BuildConfig.NATIVE_HDR_PROTOTYPE && native == true) ||
                        prepared.nativeHdrVideo()?.let { video ->
                            video.format.supportedOn(display) && video.hasNativeDecoder()
                        } == true)
                val next = prepared.player(useNative, hardware, transition?.options, framing,
                    app.cacheDir.resolve("mpv-shaders").path, transition?.queue ?: queue, chapter)
                Triple(next, next.info(), next.tracks())
            }
        } finally {
            prepared.close()
        }
        if (player !== expected) {
            withContext(playerIo + NonCancellable) { current.close() }
            return
        }
        if (transition != null && sleepTimer == SleepTimer.END) sleepTimer = SleepTimer.OFF
        framingChange?.cancel()
        nativeDefaultCrop = info.nativeOutput && framing == PictureFraming.CROP_BARS
        player = current
        pendingSeek = null
        status = null
        preferNativePlayback = native
        if (nativePlayback != info.nativeOutput) {
            output = null
            subtitleOutput = null
        }
        nativePlayback = info.nativeOutput
        playingOffline = offline
        playingTitle = title
        playbackInfo = info
        playbackEpisodes = null
        episodeLoad?.cancel()
        playbackTracks = tracks
        mediaSession.setMetadata(MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, title.name).build())
        mediaSession.isActive = true
        if (!hasAudioFocus) requestPlaybackFocus()
        withContext(playerIo) { current.foreground(active && hasAudioFocus) }
        attachOutputs()
    }

    private fun pollPlayback() {
        polling = viewModelScope.launch {
            while (isActive) {
                val current = player ?: break
                try {
                    val frame = withContext(playerIo) { current.poll() }
                    if (player !== current) break
                    status = frame
                    if (nativeDefaultCrop && frame.playing && frame.nativeVideoRect != null) {
                        nativeDefaultCrop = false
                        framingChange = viewModelScope.launch {
                            try {
                                repeat(3) { attempt ->
                                    if (attempt > 0) delay(2_000)
                                    if (player !== current || cropNativeBars()) return@launch
                                }
                            } catch (error: BridgeException) {
                                showError(error)
                            }
                        }
                    }
                    pendingSeek?.let { seek ->
                        if (frame.ended || (frame.playing && abs(frame.position - seek.position) <= 0.75) ||
                            SystemClock.elapsedRealtime() >= seek.expiresAt) {
                            pendingSeek = null
                        }
                    }
                    updateMediaSession(frame)
                    frame.trackWarning?.let { error = it }
                    if (frame.ended) {
                        val next = frame.next
                        if (next == null) {
                            stop()
                            break
                        }
                        // Drain this session's reports before preparing or attaching its successor.
                        val offline = playingOffline
                        val native = preferNativePlayback
                        withContext(playerIo) { current.stop() }
                        if (player !== current) break
                        try {
                            val (prepared, localTitle) = withContext(if (offline) localDownloads else io) {
                                val request = when {
                                    next.kind == "Movie" -> client.prepare(next.key, false, null, offline)
                                    offline -> client.prepareNextDownload(next.key)
                                    else -> client.prepareNext(next.key)
                                }
                                request to request.downloadedTitle()
                            }
                            if (player !== current) {
                                prepared.close()
                                break
                            }
                            startPlayer(prepared, localTitle ?: next, native,
                                offline = localTitle != null, transition = frame)
                        } finally {
                            if (player !== current && player != null) current.close()
                        }
                    }
                } catch (e: Exception) {
                    if (e is CancellationException) throw e
                    stop(e.messageForUser())
                    break
                }
                delay(200)
            }
        }
    }

    fun resized(value: Output, subtitle: Boolean, native: Boolean) {
        if (native != nativePlayback) return
        if (subtitle) subtitleOutput = value else output = value
        attachOutputs()
    }

    private fun attachOutputs() {
        val video = output ?: return
        val overlay = if (nativePlayback) subtitleOutput ?: return else null
        // The native video can move and scale independently. The overlay supplies the viewport.
        val viewport = overlay ?: video
        playerCommand {
            attachSurface(video.token.toULong(), overlay?.token?.toULong(), viewport.width.toUInt(), viewport.height.toUInt())
        }
    }

    fun surfaceDestroyed(token: Long) {
        if (output?.token == token) output = null
        if (subtitleOutput?.token == token) subtitleOutput = null
        // The Rust session retains its own global reference until mpv has released the renderer.
        viewModelScope.launch {
            try {
                withContext(playerIo) { player?.detachSurface(token.toULong()) }
            } catch (e: Exception) {
                showError(e)
            } finally {
                NativeSurface.release(token)
            }
        }
    }

    fun foreground(value: Boolean) {
        active = value
        if (value) {
            if (sleepDeadline > 0L && SystemClock.elapsedRealtime() >= sleepDeadline) stop()
            if (player != null || detailThemeHasSong) requestPlaybackFocus()
            scheduleDownloads()
        } else {
            catalogWarmup?.cancel()
            abandonPlaybackFocus()
        }
        updatePlaybackFocus()
    }

    private fun requestPlaybackFocus() {
        if (active && !hasAudioFocus) {
            hasAudioFocus = audio.requestAudioFocus(audioFocus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        }
    }

    private fun abandonPlaybackFocus() {
        audio.abandonAudioFocusRequest(audioFocus)
        hasAudioFocus = false
    }

    private fun updatePlaybackFocus() {
        val allowed = active && hasAudioFocus
        playerCommand { foreground(allowed) }
    }

    fun pause() = playerCommand { togglePause() }

    fun seek(seconds: Double) {
        if (player == null || playbackInfo?.seekable != true || !seconds.isFinite()) return
        val end = status?.duration?.takeIf { it.isFinite() && it > 0.0 }
        val target = seconds.coerceIn(0.0, end ?: Double.MAX_VALUE)
        // Keep the chosen position visible while the next mpv status is in flight.
        val request = PendingSeek(target, SystemClock.elapsedRealtime() + 5_000)
        pendingSeek = request
        playerCommand(onFailure = { if (pendingSeek === request) pendingSeek = null }) { seek(target) }
    }

    fun skip(seconds: Double) = seek(timelinePosition + seconds)
    fun skipChapter(forward: Boolean) {
        val position = timelinePosition
        playerCommand { seekChapter(position, forward) }
    }
    fun holdSpeed(hold: Boolean) = playerCommand { holdSpeed(hold) }

    suspend fun seekThumbnail(seconds: Double): Bitmap? {
        if (playbackInfo?.hasSeekPreviews != true) return null
        val expected = player ?: return null
        return withContext(previews) {
            if (player !== expected) return@withContext null
            val tile = expected.seekThumbnail(seconds) ?: return@withContext null
            val width = tile.width.toInt()
            val height = tile.height.toInt()
            val colors = IntArray(width * height)
            ByteBuffer.wrap(tile.bgra).order(ByteOrder.LITTLE_ENDIAN).asIntBuffer().get(colors)
            Bitmap.createBitmap(colors, width, height, Bitmap.Config.ARGB_8888)
        }
    }

    fun subtitlePosition(position: Double) = playerCommand { setSubtitlePosition(position) }
    fun watchCredits() = playerCommand { watchCredits() }
    fun playNext() = playerCommand { playNext() }
    fun playPrevious() = playerCommand { playPrevious() }
    fun playbackOptions(change: (PlaybackOptions) -> PlaybackOptions) = playerCommand {
        setOptions(change(options()))
    }
    fun choosePictureFraming(framing: PictureFraming) {
        nativeDefaultCrop = false
        framingChange?.cancel()
        if (status?.options?.framing == framing && status?.options?.zoom == 1.0) return
        if (nativePlayback && framing == PictureFraming.CROP_BARS) {
            framingChange = viewModelScope.launch {
                try {
                    if (!cropNativeBars()) throw BridgeException.Failed("No clear top and bottom bars found. Try a brighter scene.")
                } catch (error: Exception) {
                    if (error is CancellationException) throw error
                    showError(error)
                }
            }
        } else playerCommand { setFraming(framing) }
    }

    private suspend fun cropNativeBars(): Boolean {
        val expected = player ?: return false
        val video = output ?: return false
        val surface = video.surface ?: return false
        val frame = copySurface(surface, 192, 108) ?: return false
        try {
            val rgba = withContext(Dispatchers.Default) {
                val pixels = IntArray(frame.width * frame.height)
                frame.getPixels(pixels, 0, frame.width, 0, 0, frame.width, frame.height)
                val bytes = ByteArray(pixels.size * 4)
                pixels.forEachIndexed { index, pixel ->
                    bytes[index * 4] = (pixel shr 16).toByte()
                    bytes[index * 4 + 1] = (pixel shr 8).toByte()
                    bytes[index * 4 + 2] = pixel.toByte()
                }
                bytes
            }
            return withContext(playerIo) {
                player === expected && output?.token == video.token &&
                    expected.setNativeCrop(rgba, frame.width.toUInt(), frame.height.toUInt())
            }
        } finally {
            frame.recycle()
        }
    }

    private suspend fun copySurface(surface: Surface, width: Int, height: Int): Bitmap? =
        suspendCancellableCoroutine { continuation ->
            val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            try {
                PixelCopy.request(surface, bitmap, { result ->
                    if (result == PixelCopy.SUCCESS && continuation.isActive) {
                        continuation.resume(bitmap)
                    } else {
                        bitmap.recycle()
                        if (continuation.isActive) continuation.resume(null)
                    }
                }, Handler(Looper.getMainLooper()))
            } catch (_: IllegalArgumentException) {
                bitmap.recycle()
                continuation.resume(null)
            }
        }

    fun captureFrame(onCaptured: () -> Unit) {
        if (capturingFrame || capturedFrame != null) return
        val video = output ?: return
        val overlay = subtitleOutput.takeIf { nativePlayback }
        val rect = status?.nativeVideoRect
        // Sample both layers before the document picker can replace the Surface.
        capturingFrame = true
        viewModelScope.launch {
            var unclaimed: Bitmap? = null
            try {
                val surface = video.surface ?: throw BridgeException.Failed("The video surface is not ready.")
                val scale = minOf(1f, 4096f / maxOf(video.width, video.height))
                val frame = copySurface(surface, (video.width * scale).toInt(), (video.height * scale).toInt())
                    ?: throw BridgeException.Failed("Could not capture the current video frame.")
                unclaimed = frame
                if (overlay != null && rect != null && rect.viewportWidth == overlay.width &&
                    rect.viewportHeight == overlay.height) {
                    overlay.surface?.let { copySurface(it, overlay.width, overlay.height) }?.let { subtitles ->
                        try {
                            val target = Rect((-rect.left * scale).toInt(), (-rect.top * scale).toInt(),
                                ((rect.viewportWidth - rect.left) * scale).toInt(),
                                ((rect.viewportHeight - rect.top) * scale).toInt())
                            Canvas(frame).drawBitmap(subtitles, null, target, null)
                        } finally {
                            subtitles.recycle()
                        }
                    }
                }
                if (output?.token == video.token) {
                    capturedFrame = frame
                    unclaimed = null
                    onCaptured()
                }
            } catch (error: Exception) {
                if (error is CancellationException) throw error
                capturedFrame?.recycle()
                capturedFrame = null
                showError(error)
            } finally {
                unclaimed?.recycle()
                capturingFrame = false
            }
        }
    }

    fun saveCapturedFrame(uri: Uri?) {
        val frame = capturedFrame ?: return
        capturedFrame = null
        if (uri == null) {
            frame.recycle()
            return
        }
        viewModelScope.launch {
            try {
                withContext(io) {
                    val saved = app.contentResolver.openOutputStream(uri)?.use {
                        frame.compress(Bitmap.CompressFormat.PNG, 100, it)
                    }
                    if (saved != true) throw BridgeException.Failed("Could not save the frame.")
                }
                Toast.makeText(app, "Frame saved", Toast.LENGTH_SHORT).show()
            } catch (error: Exception) {
                if (error is CancellationException) throw error
                showError(error)
            } finally {
                frame.recycle()
            }
        }
    }

    fun chooseSleepTimer(timer: SleepTimer) {
        sleepJob?.cancel()
        sleepTimer = timer
        sleepDeadline = 0L
        playerCommand { setSleepAtEnd(timer == SleepTimer.END) }
        if (timer.minutes > 0) {
            val millis = timer.minutes * 60_000L
            sleepDeadline = SystemClock.elapsedRealtime() + millis
            sleepJob = viewModelScope.launch {
                delay(millis)
                stop()
            }
        }
    }

    fun sleepTimerLabel(): String = if (sleepDeadline > 0L) {
        val minutes = (sleepDeadline - SystemClock.elapsedRealtime() + 59_999L) / 60_000L
        "${minutes.coerceAtLeast(1)} min left"
    } else sleepTimer.label

    fun loadPlaybackEpisodes() {
        val title = playingTitle ?: return
        if (title.kind != "Episode") return
        val offline = playingOffline
        val current = player ?: return
        if (episodeLoad?.isActive == true || playbackEpisodes != null) return
        episodeLoad = viewModelScope.launch {
            try {
                val episodes = withContext(io) { client.playbackEpisodes(title.key, offline) }
                if (player === current) playbackEpisodes = episodes
            } catch (e: Exception) {
                if (player === current) {
                    playbackEpisodes = emptyList()
                    showError(e)
                }
            }
        }
    }

    fun chooseEpisode(title: Title, enqueue: Boolean = false) = playerCommand { chooseEpisode(title, enqueue) }
    fun removeQueuedEpisode(title: Title) = playerCommand { removeQueuedEpisode(title) }

    private fun updateMediaSession(frame: PlayerStatus) {
        var actions = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_STOP
        if (playbackInfo?.seekable == true) actions = actions or PlaybackState.ACTION_SEEK_TO
        if (playbackInfo?.previous != null) actions = actions or PlaybackState.ACTION_SKIP_TO_PREVIOUS
        if (playbackInfo?.next != null || frame.queue.isNotEmpty()) actions = actions or PlaybackState.ACTION_SKIP_TO_NEXT
        val state = when {
            frame.ended -> PlaybackState.STATE_STOPPED
            frame.paused -> PlaybackState.STATE_PAUSED
            frame.buffering || !frame.playing -> PlaybackState.STATE_BUFFERING
            else -> PlaybackState.STATE_PLAYING
        }
        val rate = if (frame.speedBoost) 2f else frame.options.speed.toFloat()
        mediaSession.setPlaybackState(PlaybackState.Builder().setActions(actions)
            .setState(state, (frame.position * 1000).toLong(),
                if (state == PlaybackState.STATE_PLAYING) rate else 0f).build())
    }

    fun chooseAudio(track: Track) = playerCommand { changeAudio(track.index) }
    fun chooseEmbeddedSubtitle(track: Track?) = playerCommand { changeEmbeddedSubtitle(track?.index) }
    fun chooseQuality(preference: StreamPreference) = playerCommand { changeQuality(preference) }

    fun saveSeriesTracks() = request {
        val current = player ?: return@request
        withContext(playerIo) { if (player === current) current.applySeriesTracks() }
        if (player === current) Toast.makeText(app, "Tracks saved for this series", Toast.LENGTH_SHORT).show()
    }

    fun stop(message: String? = null) {
        nativeDefaultCrop = false
        framingChange?.cancel()
        val finished = player ?: return
        player = null
        polling?.cancel()
        episodeLoad?.cancel()
        sleepJob?.cancel()
        sleepTimer = SleepTimer.OFF
        sleepDeadline = 0L
        mediaSession.isActive = false
        abandonPlaybackFocus()
        refreshCards()
        playingTitle = null
        pendingSeek = null
        status = null
        details = null
        detailParents.clear()
        selectedChildren.clear()
        restoreGrid = openedFrom
        busy = true
        viewModelScope.launch {
            try {
                disposePlayer(finished)
                refreshDownloads()
                if (tab == HomeTab.DISCOVER && destination == BrowserDestination.HOME && !downloadsVisible && !libraryOffline) {
                    destinations.loadDiscover(force = true)
                }
            } catch (e: Exception) {
                showError(e)
            } finally {
                busy = false
                if (message != null) error = message
            }
        }
    }

    private suspend fun disposePlayer(current: Player) = withContext(playerIo + NonCancellable) {
        try {
            current.stop()
        } finally {
            current.close()
        }
    }

    fun dismissError() { error = null }

    fun openDownloads() {
        showDownloads(DownloadSection.ACTIVITY)
    }

    fun openDownloadedLibrary() {
        showDownloads(DownloadSection.LIBRARY)
    }

    fun showDownloads(section: DownloadSection) {
        downloadSection = section
        downloadsVisible = true
        refreshDownloads()
    }

    suspend fun downloadOptions(title: Title, choice: Selection): List<DownloadOption> =
        withContext(io) { client.downloadOptions(title.key, choice) }

    fun queueDownload(rendition: DownloadRendition = DownloadRendition.ORIGINAL) {
        val title = details?.title ?: return
        val choice = selection
        request {
            withContext(io) { client.queueDownload(title.key, choice, rendition) }
            details = null
            detailParents.clear()
            selectedChildren.clear()
            openDownloads()
            startQueuedDownloads()
        }
    }

    fun setSeriesSync(settings: SeriesDownloads) {
        val detail = details ?: return
        request {
            withContext(downloadMaintenance) { client.setSeriesSync(detail.title.key, settings) }
            if (details?.title?.key == detail.title.key) details = details?.copy(seriesDownloads = settings)
            maintainDownloads(syncNow = false)
            startQueuedDownloads()
        }
    }

    fun pauseDownload(download: SavedDownload) = request {
        withContext(localDownloads) { client.setDownloadPaused(download.key, !download.paused) }
        refreshDownloads()
        if (download.paused) startQueuedDownloads()
    }

    fun pinDownload(download: SavedDownload) = request {
        withContext(downloadMaintenance) { client.setDownloadPinned(download.key, !download.pinned) }
        refreshDownloads()
    }

    fun removeDownload(download: SavedDownload) = request {
        withContext(localDownloads) { client.removeDownload(download.key) }
        refreshDownloads()
    }

    fun clearDownloadActivity() = request {
        val origin = libraryProfile?.key ?: return@request
        val active = runtime.downloadWork.activeKey
        withContext(localDownloads) { client.clearDownloadActivity(origin, active) }
        refreshDownloads()
    }

    fun syncDownloads() = request { maintainDownloads(syncNow = true) }

    private suspend fun maintainDownloads(syncNow: Boolean) {
        val accounts = if (syncNow) listOfNotNull(libraryProfile) else profiles.filterNot { it.key in offlineAccounts }
        withContext(downloadMaintenance) {
            for (account in accounts) {
                try {
                    client.maintainDownloads(account.key, syncNow)
                } catch (e: BridgeException) {
                    if (syncNow) throw e
                }
            }
        }
        if (downloadsVisible) refreshDownloads()
    }

    private fun refreshDownloads() {
        val origin = libraryProfile?.key ?: return
        refreshDownloadsJob?.cancel()
        refreshDownloadsJob = viewModelScope.launch {
            try {
                val library = withContext(localDownloads) { client.downloadLibrary(origin) }
                if (libraryProfile?.key == origin) downloadLibrary = library
            } catch (e: Exception) {
                if (e is CancellationException) throw e
                if (downloadsVisible && libraryProfile?.key == origin) showError(e)
            }
        }
    }

    private fun markOffline(origin: String, offline: Boolean) {
        if (offline != (origin in offlineAccounts)) refreshCards()
        checkedConnections.add(origin)
        offlineAccounts = if (offline) offlineAccounts + origin else offlineAccounts - origin
    }

    private suspend fun refreshOpenDetails(origin: String, offline: Boolean) {
        val current = details ?: return
        if (current.title.key.origin != origin || current.offline == offline || busy || playingTitle != null) return
        val chosen = selection
        val explicit = chosen.takeUnless { it == current.selection }
        val updated = try {
            val parent = detailParents.lastOrNull()?.title?.key
            withContext(if (offline) localDownloads else io) {
                client.childDetails(current.title.key, offline, explicit, parent)
            }
        } catch (_: BridgeException) {
            return
        }
        if (details === current && selection == chosen && !busy && playingTitle == null) {
            markOffline(origin, updated.offline)
            showDetails(updated)
            if (explicit != null) selection = explicit
        }
    }

    private suspend fun refreshLibraryConnection() {
        val origin = libraryProfile?.key ?: return
        val now = SystemClock.elapsedRealtime()
        val interval = if (origin in offlineAccounts) 5_000 else 30_000
        if (lastConnectionProbe[origin]?.let { now - it < interval } == true) return
        lastConnectionProbe[origin] = now
        val generation = connectionGeneration
        val probe = withContext(downloadMaintenance) { client.connectionState(origin) }
        if (libraryProfile?.key != origin || generation != connectionGeneration) return
        val online = when (probe) {
            ConnectionState.ONLINE -> true
            ConnectionState.OFFLINE, ConnectionState.SIGN_IN_REQUIRED -> false
            ConnectionState.FAILED -> null
        }
        when (probe) {
            ConnectionState.SIGN_IN_REQUIRED -> signInRequired = signInRequired + origin
            ConnectionState.ONLINE -> signInRequired = signInRequired - origin
            else -> Unit
        }
        val first = checkedConnections.add(origin)
        val wasOffline = origin in offlineAccounts
        if (online != null) {
            markOffline(origin, !online)
            refreshOpenDetails(origin, !online)
        }
        if (online == true) {
            // An authenticated library probe may have just linked a legacy download directory.
            refreshDownloads()
            warmLibraryCache(origin)
        }
        if (online == false && (first || !wasOffline) && tab == HomeTab.DISCOVER && destination == BrowserDestination.HOME &&
            !downloadsVisible && details == null && playingTitle == null && !addingAccount) {
            val (cached, hasDownloads) = try {
                withContext(localDownloads) {
                    val library = client.cachedLibrary(origin)
                    library to (library == null && client.savedDownloads(origin).any { it.ready })
                }
            } catch (_: BridgeException) {
                null to false
            }
            if (libraryProfile?.key == origin && origin in offlineAccounts && !downloadsVisible &&
                tab == HomeTab.DISCOVER && destination == BrowserDestination.HOME && details == null &&
                playingTitle == null && !addingAccount) {
                if (cached != null) selectLibrary(cached)
                else if (hasDownloads) openDownloadedLibrary()
            }
        } else if ((first && online != false || wasOffline && online == true) &&
            destination == BrowserDestination.HOME && !downloadsVisible) {
            if (tab == HomeTab.DISCOVER) destinations.loadDiscover(force = wasOffline)
            else if (wasOffline) loadLibrary()
        }
    }

    private fun warmLibraryCache(origin: String) {
        if (!active || catalogWarmup?.isActive == true) return
        catalogWarmup = viewModelScope.launch {
            for (library in BrowseLibrary.entries) {
                if (!active || libraryProfile?.key != origin || origin in offlineAccounts) break
                try {
                    withContext(catalogCacheIo) { client.cacheLibrary(origin, library) }
                } catch (_: BridgeException) {
                    break
                }
            }
        }
    }

    private suspend fun startQueuedDownloads() {
        if (!active || profile == null || runtime.downloadWork.running) return
        val accounts = profiles.filterNot { it.key in offlineAccounts }
        val queued = withContext(localDownloads) {
            accounts.any { account ->
                try {
                    client.nextDownload(account.key)?.use { true } ?: false
                } catch (_: BridgeException) {
                    false
                }
            }
        }
        if (queued && active && profile != null && !runtime.downloadWork.running) DownloadService.start(app)
    }

    private fun scheduleDownloads() {
        if (!active || profile == null) return
        if (maintenanceWorker?.isActive != true) maintenanceWorker = viewModelScope.launch {
            while (isActive && active && profile != null) {
                startQueuedDownloads()
                refreshLibraryConnection()
                maintainDownloads(syncNow = false)
                delay(5000)
            }
        }
    }

    private fun playerCommand(onFailure: () -> Unit = {}, block: Player.() -> Unit) {
        val current = player ?: return
        viewModelScope.launch {
            try {
                withContext(playerIo) { if (player === current) current.block() }
            } catch (e: Exception) {
                onFailure()
                showError(e)
            }
        }
    }

    private fun request(block: suspend () -> Unit) {
        if (busy || !::client.isInitialized) return
        busy = true
        error = null
        viewModelScope.launch {
            try {
                block()
            } catch (e: Exception) {
                showError(e)
            } finally {
                busy = false
            }
        }
    }

    private fun showError(e: Exception) {
        if (e is CancellationException) throw e
        error = e.messageForUser()
    }

    private fun Exception.messageForUser(): String =
        if (this is BridgeException) message ?: "RustyFin could not complete the action."
        else "RustyFin could not complete the action. Try again."

    override fun onCleared() {
        cancelPairing()
        capturedFrame?.recycle()
        capturedFrame = null
        cast.close()
        app.unregisterReceiver(noisyOutput)
        mediaSession.release()
        abandonPlaybackFocus()
        val remaining = player
        player = null
        CoroutineScope(SupervisorJob() + playerIo).launch {
            if (remaining != null) {
                try {
                    remaining.stop()
                } catch (_: BridgeException) {
                    // The activity is gone. The terminal report still ran through the same session.
                } finally {
                    remaining.close()
                }
            }
            playerIo.close()
        }
        output?.let { NativeSurface.release(it.token) }
        subtitleOutput?.let { NativeSurface.release(it.token) }
        super.onCleared()
    }
}
