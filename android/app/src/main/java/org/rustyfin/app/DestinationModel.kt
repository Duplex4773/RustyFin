package org.rustyfin.app

import android.content.ContentResolver
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.rustyfin.bridge.BridgeException
import org.rustyfin.bridge.Client
import org.rustyfin.bridge.DiscoverSnapshot
import org.rustyfin.bridge.PhoneSettings
import org.rustyfin.bridge.Profile
import org.rustyfin.bridge.SearchCategory
import org.rustyfin.bridge.ServiceKind
import org.rustyfin.bridge.SettingsChange
import org.rustyfin.bridge.Title
import org.rustyfin.bridge.TitleKey
import java.io.ByteArrayOutputStream

internal enum class HomeTab(val label: String) {
    DISCOVER("Discover"), MOVIES("Movies"), SHOWS("Shows"), COLLECTIONS("Collections"),
}

internal enum class BrowserDestination { HOME, SEARCH, SETTINGS, SHELF }

internal data class SearchKey(val origin: String, val category: SearchCategory)
internal data class SearchSection(
    val key: SearchKey,
    val profile: String,
    val titles: List<Title>,
    val total: Int,
    val offset: UInt,
)

@OptIn(ExperimentalCoroutinesApi::class)
internal class DestinationModel(
    private val scope: CoroutineScope,
    private val bridge: () -> Client,
    private val profile: () -> Profile?,
    private val accounts: () -> List<Profile>,
    private val disk: CoroutineDispatcher,
    private val vault: Credentials,
    private val resolver: ContentResolver,
) {
    private val network = Dispatchers.IO.limitedParallelism(8)
    private var homeJob: Job? = null
    private var searchJob: Job? = null
    private var searchSerial = 0
    private var settingsSerial = 0
    private var homeProfile: String? = null
    private var homeDirty = true

    var discover by mutableStateOf<DiscoverSnapshot?>(null)
        private set
    var discoverLoading by mutableStateOf(false)
        private set
    var discoverError by mutableStateOf<String?>(null)
        private set
    var settings by mutableStateOf<PhoneSettings?>(null)
        private set
    var settingsBusy by mutableStateOf(false)
        private set
    var settingsMessage by mutableStateOf<String?>(null)
        private set
    var services by mutableStateOf<Map<ServiceKind, String>>(emptyMap())
        private set
    var query by mutableStateOf("")
        private set
    var searchHistory by mutableStateOf<List<String>>(emptyList())
        private set
    var searchResults by mutableStateOf<List<SearchSection>>(emptyList())
        private set
    var searchPending by mutableStateOf(false)
        private set
    var searchErrors by mutableStateOf(0)
        private set
    var searchMore by mutableStateOf<Set<SearchKey>>(emptySet())
        private set

    fun profileChanged() {
        reset()
        loadSettings()
        readSearchHistory()
    }

    fun reset() {
        homeJob?.cancel()
        searchJob?.cancel()
        homeDirty = true
        homeProfile = null
        discover = null
        discoverLoading = false
        discoverError = null
        settingsSerial++
        settings = null
        settingsBusy = false
        settingsMessage = null
        services = emptyMap()
        searchSerial++
        query = ""
        searchHistory = emptyList()
        searchResults = emptyList()
        searchPending = false
        searchErrors = 0
        searchMore = emptySet()
    }

    fun invalidateHome() {
        homeDirty = true
        homeJob?.cancel()
        discoverLoading = false
        discover = null
    }

    fun favouriteChanged(key: TitleKey, enabled: Boolean) {
        val snapshot = discover ?: return
        discover = snapshot.copy(
            featured = snapshot.featured.map { card ->
                if (card.title.key == key) card.copy(title = card.title.copy(favourite = enabled)) else card
            },
            rows = snapshot.rows.map { row -> row.copy(cards = row.cards.map { card ->
                if (card.title.key == key) card.copy(title = card.title.copy(favourite = enabled)) else card
            }) },
        )
    }

    fun loadDiscover(force: Boolean = false) {
        val owner = profile()?.key ?: return
        if (!force && homeProfile == owner && !homeDirty && (homeJob?.isActive == true || discover != null)) return
        homeJob?.cancel()
        if (homeProfile != owner) discover = null
        homeProfile = owner
        homeDirty = false
        discoverLoading = true
        discoverError = null
        homeJob = scope.launch {
            try {
                val load = withContext(network) { bridge().startDiscover(owner) }
                try {
                    coroutineScope {
                        var accepted = -1L
                        val count = withContext(network) { load.count().toInt() }
                        for (index in 0 until count) launch {
                            val snapshot = withContext(network) {
                                load.loadFeed(index.toUInt())
                                bridge().discoverSnapshot(load)
                            }
                            val revision = snapshot.revision.toLong()
                            if (owner == profile()?.key && revision >= accepted) {
                                accepted = revision
                                if (snapshot.rows.isNotEmpty() || snapshot.featured.isNotEmpty() || !snapshot.loading) {
                                    discover = snapshot
                                }
                                discoverLoading = snapshot.loading
                            }
                        }
                    }
                } finally {
                    withContext(NonCancellable + network) { load.cancel(); load.close() }
                }
            } catch (e: Exception) {
                if (e is CancellationException) throw e
                discoverError = "Could not load Discover."
                discoverLoading = false
            }
        }
    }

    fun loadSettings() {
        if (settingsBusy) return
        val owner = profile()?.key ?: return
        val serial = ++settingsSerial
        scope.launch {
            try {
                val result = withContext(disk) { bridge().phoneSettings(owner) to connectedServices(owner) }
                if (settingsSerial != serial || profile()?.key != owner) return@launch
                val changedScope = settings?.searchAll != result.first.searchAll
                settings = result.first
                services = result.second
                if (changedScope && query.isNotBlank()) runSearch()
            } catch (e: Exception) {
                if (e is CancellationException) throw e
                if (settingsSerial == serial) settingsMessage = e.userMessage("Could not open settings.")
            }
        }
    }

    fun save(change: SettingsChange) = settingAction { owner ->
        val previous = settings
        val next = withContext(disk) { bridge().updatePhoneSettings(owner, change) }
        if (profile()?.key == owner) {
            settings = next
            when (change) {
                is SettingsChange.Shelf, is SettingsChange.Recommendations, SettingsChange.ResetHome -> invalidateHome()
                else -> Unit
            }
            if (query.isNotBlank() && previous?.searchAll != next.searchAll) runSearch()
        }
    }

    fun exportSettings(owner: String, uri: Uri) = settingAction(owner) {
        withContext(disk) {
            val bytes = bridge().exportPhoneSettings(owner)
            checkNotNull(resolver.openOutputStream(uri, "wt")).use { it.write(bytes) }
        }
        if (profile()?.key == owner) settingsMessage = "Settings exported."
    }

    fun importSettings(owner: String, uri: Uri) = settingAction(owner) {
        val next = withContext(disk) {
            val input = checkNotNull(resolver.openInputStream(uri))
            val bytes = input.use { stream ->
                val data = ByteArrayOutputStream()
                val buffer = ByteArray(8192)
                while (true) {
                    val count = stream.read(buffer)
                    if (count == -1) break
                    if (data.size() + count > 1024 * 1024) throw BridgeException.Failed("The settings file is too large.")
                    data.write(buffer, 0, count)
                }
                data.toByteArray()
            }
            bridge().importPhoneSettings(owner, bytes)
        }
        if (profile()?.key == owner) {
            settings = next
            invalidateHome()
            if (query.isNotBlank()) runSearch()
            settingsMessage = "Settings imported."
        }
    }

    fun connectService(kind: ServiceKind, address: String, secret: String) = settingAction { owner ->
        withContext(network) { bridge().checkService(kind, address.trim(), secret) }
        if (profile()?.key != owner) return@settingAction
        val next = withContext(disk) {
            vault.saveService(owner, kind.name, address.trim(), secret.trim())
            connectedServices(owner)
        }
        if (profile()?.key == owner) services = next
    }

    fun disconnectService(kind: ServiceKind) = settingAction { owner ->
        val next = withContext(disk) {
            vault.deleteService(owner, kind.name)
            connectedServices(owner)
        }
        if (profile()?.key == owner) services = next
    }

    fun dismissSettingsMessage() { settingsMessage = null }

    private fun connectedServices(owner: String) = ServiceKind.entries.mapNotNull { kind ->
        vault.serviceAddress(owner, kind.name)?.let { kind to it }
    }.toMap()

    private fun settingAction(owner: String? = profile()?.key, action: suspend (String) -> Unit) {
        if (owner == null || owner != profile()?.key || settingsBusy) return
        settingsBusy = true
        settingsMessage = null
        val serial = ++settingsSerial
        scope.launch {
            try {
                action(owner)
            } catch (e: Exception) {
                if (e is CancellationException) throw e
                if (settingsSerial == serial) settingsMessage = e.userMessage("Could not complete this settings action.")
            } finally {
                if (settingsSerial == serial) settingsBusy = false
            }
        }
    }

    fun readSearchHistory() {
        val owner = profile()?.key ?: return
        scope.launch {
            try {
                val history = withContext(disk) { bridge().searchHistory(owner) }
                if (profile()?.key == owner) searchHistory = history
            } catch (e: BridgeException) {
                if (profile()?.key == owner) searchHistory = emptyList()
            }
        }
    }

    fun rememberQuery() {
        val owner = profile()?.key ?: return
        val term = query.trim()
        if (term.isEmpty()) return
        scope.launch {
            try {
                val history = withContext(disk) { bridge().saveSearch(owner, term) }
                if (profile()?.key == owner) searchHistory = history
            } catch (_: BridgeException) {
                // A failed history write does not discard the current search.
            }
        }
    }

    fun changeQuery(value: String) {
        query = value
        runSearch()
    }

    fun submitSearch() {
        rememberQuery()
        runSearch(debounce = false)
    }

    fun runSearch(debounce: Boolean = true) {
        val owner = profile() ?: return
        val term = query.trim()
        searchJob?.cancel()
        val serial = ++searchSerial
        searchResults = emptyList()
        searchErrors = 0
        searchMore = emptySet()
        searchPending = term.isNotEmpty()
        if (term.isEmpty()) return
        val connected = if (settings?.searchAll == true) {
            (listOf(owner) + accounts()).distinctBy(Profile::key)
        } else listOf(owner)
        searchJob = scope.launch {
            try {
                if (debounce) delay(300)
                coroutineScope {
                    for (account in connected) for (category in SearchCategory.entries) launch {
                        val key = SearchKey(account.key, category)
                        try {
                            val page = withContext(network) { bridge().searchTitles(key.origin, category, term, 0u) }
                            if (searchSerial == serial && page.titles.isNotEmpty()) {
                                val next = SearchSection(key, account.name, page.titles, page.total.toInt(), page.nextOffset)
                                searchResults = (searchResults + next).sortedWith(
                                    compareBy<SearchSection> { it.key.category.ordinal }
                                        .thenBy { section -> connected.indexOfFirst { it.key == section.key.origin } },
                                )
                            }
                        } catch (e: BridgeException) {
                            if (searchSerial == serial) searchErrors++
                        }
                    }
                }
            } finally {
                if (searchSerial == serial) searchPending = false
            }
        }
    }

    fun loadMore(result: SearchSection) {
        if (result.key in searchMore || result.offset.toInt() >= result.total) return
        val serial = searchSerial
        val term = query.trim()
        searchMore = searchMore + result.key
        scope.launch {
            try {
                val page = withContext(network) {
                    bridge().searchTitles(result.key.origin, result.key.category, term, result.offset)
                }
                if (serial == searchSerial) {
                    searchResults = searchResults.map {
                        if (it.key != result.key) it else it.copy(
                            titles = (it.titles + page.titles).distinctBy(Title::key),
                            total = page.total.toInt(),
                            offset = page.nextOffset,
                        )
                    }
                }
            } catch (_: BridgeException) {
                if (serial == searchSerial) searchErrors++
            } finally {
                if (serial == searchSerial) searchMore = searchMore - result.key
            }
        }
    }
}

private fun Exception.userMessage(fallback: String): String =
    if (this is BridgeException) message ?: fallback else fallback
