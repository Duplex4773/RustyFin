package org.rustyfin.app

import android.os.Environment
import android.os.storage.StorageManager
import android.text.format.Formatter
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.rustyfin.bridge.GridSize
import org.rustyfin.bridge.DownloadCodec
import org.rustyfin.bridge.PhoneSettings
import org.rustyfin.bridge.PictureFraming
import org.rustyfin.bridge.ServiceKind
import org.rustyfin.bridge.SettingsChange

internal val streamBitrateLimits = listOf(20_000_000u, 12_000_000u, 8_000_000u, 5_000_000u,
    3_000_000u, 2_000_000u, 1_000_000u, 500_000u)

internal fun DownloadCodec.label() = when (this) {
    DownloadCodec.H264 -> "H.264"
    DownloadCodec.H265 -> "H.265"
}

private enum class SettingsPage(val title: String) {
    MAIN("Settings"), APPEARANCE("Appearance"), PLAYBACK("Video playback"), HOME("Customize Home"),
    PROFILES("Profiles"), SERVICES("External services"), DOWNLOADS("Download destination");
}

@Composable
internal fun SettingsScreen(model: PhoneModel, appUpdates: AppUpdateModel) {
    val destination = model.destinations
    val prefs = destination.settings
    val owner = model.libraryProfile
    var page by rememberSaveable { mutableStateOf(SettingsPage.MAIN) }
    var service by rememberSaveable { mutableStateOf<ServiceKind?>(null) }
    var confirmSignOut by remember { mutableStateOf(false) }
    var importOwner by rememberSaveable { mutableStateOf<String?>(null) }
    var exportOwner by rememberSaveable { mutableStateOf<String?>(null) }
    val importFile = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        val key = importOwner
        importOwner = null
        if (key != null && uri != null) destination.importSettings(key, uri)
    }
    val exportFile = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        val key = exportOwner
        exportOwner = null
        if (key != null && uri != null) destination.exportSettings(key, uri)
    }
    val back: () -> Unit = {
        destination.dismissSettingsMessage()
        when {
            service != null -> service = null
            page != SettingsPage.MAIN -> page = SettingsPage.MAIN
            else -> model.closeDestination()
        }
    }
    BackHandler(page != SettingsPage.MAIN || service != null, onBack = back)

    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        DestinationHeader(service?.label() ?: page.title, back)
        if (destination.settingsBusy) LinearProgressIndicator(Modifier.fillMaxWidth())
        destination.settingsMessage?.let { message ->
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp),
                verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                Text(message, modifier = Modifier.weight(1f), color = Secondary)
                TextButton(onClick = destination::dismissSettingsMessage) { Text("Dismiss") }
            }
        }
        key(page, service) {
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
                verticalArrangement = Arrangement.spacedBy(24.dp),
            ) {
                when (page) {
                    SettingsPage.MAIN -> {
                        owner?.let {
                            Text("Settings for ${it.name}", style = MaterialTheme.typography.bodyMedium, color = Secondary)
                        }
                        SettingsGroup("Playback and appearance") {
                            SettingsLink("Video playback", "Default ${model.defaultPictureFraming.label} framing, decoder and subtitles") {
                                page = SettingsPage.PLAYBACK
                            }
                            SettingsLink("Customize Home", "Featured titles, recommendations and shelves") {
                                page = SettingsPage.HOME
                            }
                            SettingsLink("Appearance", "Artwork, light, motion and badges") {
                                page = SettingsPage.APPEARANCE
                            }
                            if (prefs != null) GridSetting(prefs, destination)
                        }
                        SettingsGroup("Connections") {
                            SettingsLink("Profiles", "Switch accounts or add a Jellyfin connection") {
                                page = SettingsPage.PROFILES
                            }
                            SettingsLink("External services", "Seerr, AniList and MDBList") {
                                page = SettingsPage.SERVICES
                            }
                            if (prefs != null) {
                                SettingsSwitch("Search all servers", prefs.searchAll, !destination.settingsBusy) {
                                    destination.save(SettingsChange.SearchAll(it))
                                }
                            }
                        }
                        SettingsGroup("Offline") {
                            SettingsLink("Downloads", "Manage saved titles and sync offline progress", action = model::openDownloads)
                            SettingsLink("Download destination", if (prefs?.downloadDestination == null) "App storage" else "Shared device storage") {
                                page = SettingsPage.DOWNLOADS
                            }
                        }
                        if (BuildConfig.APPLICATION_ID == UPDATE_PACKAGE_ID) AppUpdateSettings(appUpdates)
                        SettingsGroup("Advanced") {
                            SettingsLink("Export settings", "Save this profile's preferences", prefs != null && !destination.settingsBusy) {
                                exportOwner = owner?.key
                                exportFile.launch("RustyFin-settings.json")
                            }
                            SettingsLink("Import settings", "Apply preferences from a RustyFin backup", !destination.settingsBusy) {
                                importOwner = owner?.key
                                importFile.launch(arrayOf("application/json", "text/plain", "application/octet-stream"))
                            }
                        }
                        if (BuildConfig.APPLICATION_ID != UPDATE_PACKAGE_ID) {
                            Text("RustyFin ${BuildConfig.VERSION_NAME}", style = MaterialTheme.typography.labelMedium,
                                color = Secondary)
                        }
                    }
                    SettingsPage.PLAYBACK -> {
                        SettingsGroup("Picture framing") {
                            ChoiceRow("Default picture framing") {
                                PictureFraming.entries.forEach { framing ->
                                    FilterChip(
                                        selected = model.defaultPictureFraming == framing,
                                        label = { Text(framing.label) },
                                        onClick = { model.chooseDefaultPictureFraming(framing) },
                                    )
                                }
                            }
                        }
                        SettingsGroup("Video decoder") {
                            ChoiceRow("Decode mode") {
                                VideoDecodeMode.entries.forEach { mode ->
                                    FilterChip(
                                        selected = model.videoDecodeMode == mode,
                                        label = { Text(mode.label) },
                                        onClick = { model.chooseVideoDecodeMode(mode) },
                                    )
                                }
                            }
                            Text("Applies when you start playback.", Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
                                color = Secondary, style = MaterialTheme.typography.bodySmall)
                        }
                        if (prefs != null) {
                            PlaybackSettings(prefs, destination)
                            DetailThemeSettings(prefs, destination)
                        }
                        CodecCompatibility()
                    }
                    SettingsPage.APPEARANCE -> if (prefs != null) AppearanceSettings(model, prefs)
                    SettingsPage.HOME -> if (prefs != null) HomeSettings(prefs, destination)
                    SettingsPage.DOWNLOADS -> if (prefs != null) {
                        DownloadDestinationSettings(prefs, destination)
                    }
                    SettingsPage.PROFILES -> SettingsGroup("Jellyfin accounts") {
                        model.profiles.forEach { profile ->
                            val status = listOfNotNull(
                                "Active account".takeIf { profile.key == model.profile?.key },
                                "Current library".takeIf { profile.key == owner?.key },
                            ).joinToString(" · ")
                            ListItem(
                                headlineContent = { Text(profile.name) },
                                supportingContent = { Text(status.ifEmpty { "Connected" }) },
                                colors = ListItemDefaults.colors(containerColor = Panel),
                            )
                            if (profile.key != owner?.key) {
                                SettingsLink("Browse ${profile.name}") { model.browse(profile) }
                            }
                            if (profile.key != model.profile?.key) {
                                SettingsLink("Make ${profile.name} active") { model.makeActive(profile) }
                            }
                        }
                        SettingsLink("Add connection", "Sign in to another Jellyfin server") { model.addAccount(true) }
                        SettingsLink("Sign out", "Remove the connected accounts from this device") { confirmSignOut = true }
                    }
                    SettingsPage.SERVICES -> {
                        val selected = service
                        if (selected == null) {
                            SettingsGroup("Connections for ${owner?.name.orEmpty()}") {
                                ServiceKind.entries.forEach { kind ->
                                    val address = destination.services[kind]
                                    SettingsLink(kind.label(), address?.ifEmpty { "Connected" } ?: "Disconnected") {
                                        destination.dismissSettingsMessage()
                                        service = kind
                                    }
                                }
                            }
                        } else {
                            key(owner?.key, selected) { ServiceSettings(selected, destination) }
                        }
                    }
                }
            }
        }
    }

    if (confirmSignOut) {
        AlertDialog(
            onDismissRequest = { confirmSignOut = false },
            title = { Text("Sign out of RustyFin?") },
            text = { Text("This removes account and service credentials from this device.") },
            confirmButton = { TextButton(onClick = { confirmSignOut = false; model.signOut() }) { Text("Sign out") } },
            dismissButton = { TextButton(onClick = { confirmSignOut = false }) { Text("Cancel") } },
        )
    }
}

private data class StorageOption(val path: String?, val label: String)

@Composable
private fun DownloadDestinationSettings(settings: PhoneSettings, model: DestinationModel) {
    val context = LocalContext.current
    val locations by produceState<List<StorageOption>?>(null, context) {
        value = withContext(Dispatchers.IO) {
            val storage = context.getSystemService(StorageManager::class.java)
            listOf(StorageOption(null, "App storage")) +
                context.getExternalFilesDirs(Environment.DIRECTORY_MOVIES).filterNotNull().mapNotNull { directory ->
                    if (Environment.getExternalStorageState(directory) != Environment.MEDIA_MOUNTED) return@mapNotNull null
                    val volume = storage?.getStorageVolume(directory)
                    val label = if (volume?.isRemovable == true) volume.getDescription(context) else "Shared device storage"
                    StorageOption(directory.absolutePath, label)
                }.distinctBy { it.path }
        }
    }
    val choices = locations
    if (choices == null) {
        LinearProgressIndicator(Modifier.fillMaxWidth())
    } else {
        SettingsGroup("Storage for new downloads") {
            if (choices.none { it.path == settings.downloadDestination }) {
                Text("Current storage unavailable", Modifier.padding(16.dp), color = Secondary)
            }
            for (option in choices) {
                val selected = option.path == settings.downloadDestination
                ListItem(
                    headlineContent = { Text(option.label) },
                    leadingContent = { RadioButton(selected, onClick = null) },
                    modifier = Modifier.selectable(
                        selected, enabled = !model.settingsBusy, role = Role.RadioButton,
                        onClick = { if (!selected) model.save(SettingsChange.DownloadDestination(option.path)) },
                    ),
                    colors = ListItemDefaults.colors(containerColor = Panel),
                )
            }
        }
    }
    SettingsGroup("Converted downloads") {
        ChoiceRow("Download codec") {
            DownloadCodec.entries.forEach { codec ->
                FilterChip(
                    selected = settings.downloadCodec == codec, enabled = !model.settingsBusy,
                    label = { Text(codec.label()) },
                    onClick = { model.save(SettingsChange.ConvertedDownloadCodec(codec)) },
                )
            }
        }
    }
}

@Composable
private fun AppUpdateSettings(model: AppUpdateModel) {
    val context = LocalContext.current
    val progress by model.progress.collectAsState()
    SettingsGroup("App updates") {
        SettingsLink("Check for updates", "RustyFin ${BuildConfig.VERSION_NAME}", enabled = !model.busy, action = model::check)
        when (val update = model.state) {
            AppUpdateState.Idle -> Unit
            AppUpdateState.Checking -> {
                LinearProgressIndicator(Modifier.fillMaxWidth())
                Text("Checking GitHub Releases…", color = Secondary)
            }
            is AppUpdateState.Available -> {
                val size = Formatter.formatShortFileSize(context, update.update.bytes.coerceAtMost(Long.MAX_VALUE.toULong()).toLong())
                Text("RustyFin ${update.update.version} is available · $size")
                if (update.permissionNeeded) {
                    Text("Allow RustyFin to install apps in Android Settings, then return here.", color = Secondary)
                    Button(onClick = { model.openInstallSettings(context::startActivity) }) { Text("Open Android Settings") }
                } else {
                    Button(onClick = model::downloadAndInstall) { Text("Download and install") }
                }
            }
            is AppUpdateState.Downloading -> {
                val fraction = if (progress.total == 0uL) 0f
                    else (progress.bytes.toDouble() / progress.total.toDouble()).toFloat().coerceIn(0f, 1f)
                LinearProgressIndicator(progress = { fraction }, modifier = Modifier.fillMaxWidth())
                Text("Downloading RustyFin ${update.update.version} · ${(fraction * 100).toInt()}%", color = Secondary)
            }
            is AppUpdateState.Installing -> {
                if (update.confirmation != null) {
                    Button(onClick = { model.openInstaller(context::startActivity) }) { Text("Open Android installer") }
                } else {
                    Text(if (update.opened) "Finish the update in the Android installer."
                        else "Preparing the Android installer…", color = Secondary)
                }
                if (update.confirmation != null || update.opened) {
                    TextButton(onClick = model::cancelInstallation) { Text("Cancel installation") }
                }
            }
            is AppUpdateState.Notice -> Text(update.text, color = if (update.error) MaterialTheme.colorScheme.error else Secondary)
        }
    }
}

@Composable
private fun CodecCompatibility() {
    val decoders by produceState<List<VideoDecoderSupport>?>(null) {
        value = withContext(Dispatchers.IO) { queryVideoDecoderSupport() }
    }
    SettingsGroup("Codec compatibility") {
        val rows = decoders
        if (rows == null) {
            LinearProgressIndicator(Modifier.fillMaxWidth())
        } else {
            Text("Hardware checks use Android’s codec list. Software checks use RustyFin’s bundled decoders. Frame rate and HDR support vary by source.",
                Modifier.padding(horizontal = 16.dp, vertical = 12.dp), color = Secondary,
                style = MaterialTheme.typography.bodySmall)
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp)) {
                Text("Codec", Modifier.weight(1f), style = MaterialTheme.typography.labelLarge)
                Text("HW", Modifier.weight(0.33f), color = Secondary, textAlign = TextAlign.Center)
                Text("SW", Modifier.weight(0.33f), color = Secondary, textAlign = TextAlign.Center)
            }
            for (codec in rows) {
                HorizontalDivider(color = Raised)
                Row(Modifier.fillMaxWidth().heightIn(min = 46.dp).padding(horizontal = 16.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Text(codec.label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                    CodecSupportMark(codec.label, "hardware", codec.hardware, Modifier.weight(0.33f))
                    CodecSupportMark(codec.label, "software", codec.software, Modifier.weight(0.33f))
                }
            }
        }
    }
}

@Composable
private fun CodecSupportMark(codec: String, decoder: String, supported: Boolean?, modifier: Modifier) {
    val status = when (supported) {
        true -> "supported"
        false -> "unavailable"
        null -> "unknown"
    }
    Box(modifier, contentAlignment = Alignment.Center) {
        val description = "$codec $decoder decoding $status"
        if (supported == null) {
            Text("—", Modifier.clearAndSetSemantics { contentDescription = description }, color = Secondary)
        } else {
            Icon(if (supported) Icons.Filled.Check else Icons.Filled.Close, description,
                tint = if (supported) PrimaryText else Secondary)
        }
    }
}

@Composable
private fun PlaybackSettings(prefs: PhoneSettings, destination: DestinationModel) {
    val enabled = !destination.settingsBusy
    SettingsGroup("Defaults for new playback") {
        SettingsSwitch("Autoplay next episode", prefs.autoplay, enabled) { destination.save(SettingsChange.Autoplay(it)) }
        SettingsSwitch("Performance overlay", prefs.performance, enabled) { destination.save(SettingsChange.Performance(it)) }
        ChoiceRow("Subtitle size") {
            listOf(32u to "Small", 42u to "Medium", 55u to "Large", 64u to "Extra large").forEach { (size, label) ->
                FilterChip(
                    selected = prefs.subtitleSize == size, enabled = enabled, label = { Text(label) },
                    onClick = { destination.save(SettingsChange.SubtitleSize(size)) },
                )
            }
        }
        ChoiceRow("Resume rewind") {
            listOf(0u, 5u, 10u, 15u).forEach { seconds ->
                FilterChip(
                    selected = prefs.resumeRewindSeconds == seconds, enabled = enabled,
                    label = { Text(if (seconds == 0u) "Off" else "$seconds s") },
                    onClick = { destination.save(SettingsChange.ResumeRewind(seconds)) },
                )
            }
        }
    }
    SettingsGroup("Streaming") {
        ChoiceRow("Maximum remote bitrate") {
            (listOf(null) + streamBitrateLimits).forEach { limit ->
                FilterChip(
                    selected = prefs.remoteBitrate == limit, enabled = enabled,
                    label = { Text(limit?.let { bitrate(it.toULong()) } ?: "Unlimited") },
                    onClick = { destination.save(SettingsChange.RemoteBitrate(limit)) },
                )
            }
        }
    }
}

@Composable
private fun DetailThemeSettings(prefs: PhoneSettings, destination: DestinationModel) {
    val enabled = !destination.settingsBusy
    SettingsGroup("Title details") {
        SettingsSwitch("Play theme songs", prefs.detailThemeSongs, enabled) {
            destination.save(SettingsChange.DetailThemeSongs(it))
        }
        SettingsSwitch("Show theme backdrops", prefs.detailThemeBackdrops, enabled) {
            destination.save(SettingsChange.DetailThemeBackdrops(it))
        }
    }
}

@Composable
private fun GridSetting(prefs: PhoneSettings, destination: DestinationModel) {
    ChoiceRow("Poster size") {
        GridSize.entries.forEach { size ->
            FilterChip(
                selected = prefs.gridSize == size, enabled = !destination.settingsBusy,
                label = { Text(size.name.lowercase().replaceFirstChar(Char::uppercaseChar)) },
                onClick = { destination.save(SettingsChange.PosterGrid(size)) },
            )
        }
    }
}

@Composable
private fun HomeSettings(prefs: PhoneSettings, destination: DestinationModel) {
    val enabled = !destination.settingsBusy
    SettingsGroup("Featured and recommendations") {
        SettingsSwitch("Rotate featured titles", prefs.rotateFeatured, enabled) {
            destination.save(SettingsChange.RotateFeatured(it))
        }
        SettingsSwitch("Use RustyFin recommendations", prefs.rustyfinRecommendations, enabled) {
            destination.save(SettingsChange.Recommendations(it))
        }
    }
    SettingsGroup("Home shelves") {
        prefs.shelves.forEach { shelf ->
            SettingsSwitch(shelf.name, shelf.visible, enabled) { destination.save(SettingsChange.Shelf(shelf.id, it)) }
        }
        SettingsLink("Reset Home layout", enabled = enabled) { destination.save(SettingsChange.ResetHome) }
    }
}

@Composable
private fun ServiceSettings(kind: ServiceKind, destination: DestinationModel) {
    val connected = destination.services[kind]
    var address by remember(connected) { mutableStateOf(connected.orEmpty()) }
    var secret by remember(connected) { mutableStateOf("") }
    val enabled = !destination.settingsBusy
    SettingsGroup(if (connected != null) "Connected" else "Connect ${kind.label()}") {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (kind == ServiceKind.SEERR) {
                OutlinedTextField(
                    value = address, onValueChange = { address = it }, label = { Text("Server URL") },
                    modifier = Modifier.fillMaxWidth(), enabled = enabled, singleLine = true,
                )
            }
            OutlinedTextField(
                value = secret, onValueChange = { secret = it },
                label = { Text(if (kind.label() == "AniList") "Access token" else "API key") },
                modifier = Modifier.fillMaxWidth(), visualTransformation = PasswordVisualTransformation(),
                enabled = enabled, singleLine = true,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(
                    onClick = {
                        destination.connectService(kind, address.trim(), secret.trim())
                        secret = ""
                    },
                    enabled = enabled && secret.isNotBlank() && (kind != ServiceKind.SEERR || address.isNotBlank()),
                ) { Text(if (connected == null) "Test and connect" else "Update connection") }
                if (connected != null) TextButton(
                    onClick = { destination.disconnectService(kind) }, enabled = enabled,
                ) { Text("Disconnect") }
            }
        }
    }
}

private fun ServiceKind.label(): String = when (this) {
    ServiceKind.SEERR -> "Seerr"
    ServiceKind.ANI_LIST -> "AniList"
    ServiceKind.MDB_LIST -> "MDBList"
}

@Composable
private fun SettingsGroup(title: String, content: @Composable ColumnScope.() -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, color = PrimaryText, style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(start = 4.dp))
        Surface(color = Panel, border = androidx.compose.foundation.BorderStroke(1.dp, Raised), shape = MaterialTheme.shapes.large) { Column(content = content) }
    }
}

@Composable
private fun SettingsLink(title: String, subtitle: String? = null, enabled: Boolean = true, action: () -> Unit) {
    ListItem(
        headlineContent = { Text(title, color = if (enabled) MaterialTheme.colorScheme.onSurface else Secondary) },
        supportingContent = subtitle?.let { { Text(it) } },
        trailingContent = { Text("›", color = Secondary, style = MaterialTheme.typography.headlineSmall) },
        modifier = Modifier.clickable(enabled = enabled, role = Role.Button, onClick = action),
        colors = ListItemDefaults.colors(containerColor = Panel, supportingColor = Secondary),
    )
}

@Composable
internal fun SettingsSwitch(label: String, checked: Boolean, enabled: Boolean, change: (Boolean) -> Unit) {
    ListItem(
        headlineContent = { Text(label) },
        trailingContent = { Switch(checked = checked, onCheckedChange = null, enabled = enabled) },
        modifier = Modifier.toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = change),
        colors = ListItemDefaults.colors(containerColor = Panel),
    )
}

@Composable
internal fun ChoiceRow(label: String, content: @Composable () -> Unit) {
    Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
        Text(label, style = MaterialTheme.typography.bodyLarge)
        androidx.compose.foundation.layout.FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { content() }
    }
}
