package org.rustyfin.app

import android.text.format.Formatter
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import org.rustyfin.bridge.SavedDownload
import org.rustyfin.bridge.SeriesDownloads

private enum class DownloadCategory(val label: String) {
    ALL("All"), MOVIES("Movies"), SHOWS("Shows"),
}

internal fun SavedDownload.description() = listOfNotNull(
    episode?.let { "S${season ?: 1} E$it" },
    edition?.takeUnless { it == quality },
    quality,
    codec?.label(),
).joinToString(" · ")

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun DownloadScreen(model: PhoneModel) {
    var group by rememberSaveable(model.libraryProfile?.key) { mutableStateOf<String?>(null) }
    var category by rememberSaveable(model.libraryProfile?.key) { mutableStateOf(DownloadCategory.ALL) }
    var remove by remember { mutableStateOf<SavedDownload?>(null) }
    val viewingLibrary = model.downloadSection == DownloadSection.LIBRARY
    val groups = remember(model.downloadLibrary.groups, category) {
        model.downloadLibrary.groups.filter { group ->
            when (category) {
                DownloadCategory.ALL -> true
                DownloadCategory.MOVIES -> group.movie
                DownloadCategory.SHOWS -> group.show
            }
        }
    }
    val byKey = remember(model.savedDownloads) { model.savedDownloads.associateBy { it.key } }
    val opened = if (viewingLibrary) groups.firstOrNull { it.id == group } else null
    val back = { if (opened == null) model.closeDestination() else group = null }
    BackHandler(enabled = opened != null, onBack = back)

    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        DestinationHeader(opened?.name ?: "Downloads", back)
        model.libraryProfile?.let {
            Text(it.name, Modifier.padding(horizontal = 16.dp), color = Secondary,
                style = MaterialTheme.typography.labelLarge)
        }
        SecondaryTabRow(selectedTabIndex = if (viewingLibrary) 0 else 1, containerColor = Canvas) {
            Tab(viewingLibrary, onClick = { model.showDownloads(DownloadSection.LIBRARY) },
                text = { Text("Downloaded library") })
            Tab(!viewingLibrary, onClick = { model.showDownloads(DownloadSection.ACTIVITY) },
                text = { Text("Download activity") })
        }
        if (viewingLibrary && opened == null) {
            FlowRow(
                Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                DownloadCategory.entries.forEach { option ->
                    FilterChip(selected = category == option, onClick = { category = option },
                        label = { Text(if (option == DownloadCategory.ALL) "All (${model.downloadLibrary.groups.size})" else option.label) })
                }
            }
            val active = model.transferActivity?.key?.let { key -> byKey[key]?.takeUnless { it.ready } }
            val continuing = groups.flatMap { it.copies }.mapNotNull { byKey[it] }.filter {
                it.ready && it.destinationAvailable && !it.damaged && !it.title.watched &&
                    it.title.kind in listOf("Movie", "Episode") && it.resumeSeconds > 0 &&
                    (it.title.runtimeSeconds?.let { duration -> it.resumeSeconds < duration } != false)
            }.distinctBy { it.title.key }
            LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (continuing.isNotEmpty()) item("continue") {
                    Text("Continue offline", style = MaterialTheme.typography.titleLarge)
                    androidx.compose.foundation.lazy.LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        items(continuing, key = { it.key.storageKey }) { copy ->
                            Surface(color = Panel, shape = MaterialTheme.shapes.medium, modifier = Modifier.width(
                                (androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp.dp - 60.dp).coerceAtMost(360.dp))) {
                                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Text(listOfNotNull(copy.seriesName, copy.title.name).joinToString(" · "),
                                        style = MaterialTheme.typography.titleMedium)
                                    Text(copy.description(), color = Secondary, style = MaterialTheme.typography.bodySmall)
                                    FormatBadge(model, copy.title, saved = copy)
                                    DetailsProgress(copy.title.runtimeSeconds, copy.resumeSeconds)
                                    LightButton(copy.playLabel(), enabled = !model.busy) { model.playDownload(copy) }
                                }
                            }
                        }
                    }
                }
                if (active != null) item("in-progress") {
                    Text("Active transfer", style = MaterialTheme.typography.titleLarge)
                    DownloadRow(model, active) { remove = active }
                }
                item("available") {
                    Text(if (groups.isEmpty()) "No saved downloads" else "Available offline",
                        style = MaterialTheme.typography.titleLarge)
                    if (groups.isEmpty()) RecoveryActions(model)
                }
                items(groups, key = { it.id }) { savedGroup ->
                    val first = savedGroup.copies.firstNotNullOfOrNull { byKey[it] } ?: return@items
                    Surface(onClick = { group = savedGroup.id }, color = Panel, shape = MaterialTheme.shapes.medium) {
                        Row(Modifier.fillMaxWidth().padding(12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            Poster(model, first.title, modifier = Modifier.size(48.dp, 72.dp), download = first, localOnly = true)
                            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                Text(savedGroup.name, style = MaterialTheme.typography.titleMedium)
                                val caption = savedGroup.episodeCount?.let { count ->
                                    if (count == 1u) "1 episode" else "$count episodes"
                                } ?: first.description()
                                if (caption.isNotBlank()) Text(caption, color = Secondary, style = MaterialTheme.typography.bodySmall)
                                Text("Downloaded", color = Available, style = MaterialTheme.typography.labelSmall)
                            }
                            Text("›", color = Muted)
                        }
                    }
                }
            }
        } else {
            val activity = model.savedDownloads.filter { it.showInActivity }
            val rows = opened?.copies?.mapNotNull { byKey[it] } ?: activity
            if (opened == null) {
                FlowRow(Modifier.fillMaxWidth().padding(horizontal = 8.dp)) {
                    TextButton(onClick = model::syncDownloads, enabled = !model.busy && !model.libraryOffline) {
                        Text("Sync offline progress")
                    }
                    if (activity.any { it.ready }) {
                        TextButton(onClick = model::clearDownloadActivity, enabled = !model.busy) {
                            Text("Clear completed")
                        }
                    }
                }
                if (rows.isEmpty()) {
                    Text("No download activity", Modifier.padding(16.dp), color = Secondary)
                    RecoveryActions(model)
                }
            }
            LazyColumn(
                contentPadding = PaddingValues(16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                items(rows, key = { it.key.storageKey }) { download ->
                    DownloadRow(model, download, onRemove = { remove = download })
                }
            }
        }
    }
    remove?.let { download ->
        AlertDialog(
            onDismissRequest = { remove = null },
            title = { Text("Remove download?") },
            text = { Text(download.title.name) },
            confirmButton = {
                TextButton(onClick = { remove = null; model.removeDownload(download) }) { Text("Remove download") }
            },
            dismissButton = { TextButton(onClick = { remove = null }) { Text("Cancel") } },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DownloadRow(model: PhoneModel, download: SavedDownload, onRemove: () -> Unit) {
    val context = LocalContext.current
    val transfer = model.transferActivity?.takeIf { it.key == download.key }
    Column(Modifier.fillMaxWidth().background(Panel, MaterialTheme.shapes.medium).padding(14.dp)) {
        Text(download.title.name, style = MaterialTheme.typography.titleSmall)
        Text(download.description(), style = MaterialTheme.typography.labelMedium, color = Secondary)
        if (download.ready) FormatBadge(model, download.title, saved = download)
        when {
            !download.destinationAvailable -> Text("Storage unavailable", color = Warning)
            download.damaged -> Text("File incomplete", color = MaterialTheme.colorScheme.error)
            !download.ready && model.libraryOffline && !download.paused -> Text("Waiting for connection", color = Secondary)
            transfer != null && !download.ready && !model.libraryOffline && !download.paused -> {
                val total = transfer.total
                if (total == null) {
                    LinearProgressIndicator(Modifier.fillMaxWidth().padding(top = 6.dp))
                } else {
                    LinearProgressIndicator(
                        progress = { (transfer.received.toDouble() / total).toFloat().coerceIn(0f, 1f) },
                        modifier = Modifier.fillMaxWidth().padding(top = 6.dp),
                    )
                }
                val received = Formatter.formatFileSize(context, transfer.received)
                val bytes = total?.let { "$received of ${Formatter.formatFileSize(context, it)}" } ?: received
                val speed = transfer.bytesPerSecond?.takeIf { it > 0 }?.let {
                    "${Formatter.formatFileSize(context, it)}/s"
                }
                Text(listOfNotNull(bytes, speed).joinToString(" · "), color = Secondary,
                    style = MaterialTheme.typography.labelMedium)
            }
            download.ready -> Text("Downloaded", color = Available, style = MaterialTheme.typography.labelMedium)
            download.paused -> Text("Paused", color = Secondary, style = MaterialTheme.typography.labelMedium)
            else -> Text("Queued", color = Secondary, style = MaterialTheme.typography.labelMedium)
        }
        FlowRow {
            if (download.ready) {
                TextButton(onClick = { model.playDownload(download) }, enabled = !model.busy) {
                    Text(download.playLabel())
                }
            } else if (download.destinationAvailable && !download.damaged) {
                TextButton(onClick = { model.pauseDownload(download) }, enabled = !model.busy) {
                    Text(if (download.paused) "Resume download" else "Pause download")
                }
            }
            if (transfer == null && download.destinationAvailable) {
                TextButton(onClick = onRemove, enabled = !model.busy) { Text("Remove download") }
            }
            if (download.automatic && download.ready) {
                TextButton(onClick = { model.pinDownload(download) }, enabled = !model.busy) {
                    Text(if (download.pinned) "Unpin" else "Keep offline")
                }
            }
        }
    }
    HorizontalDivider(color = Raised)
}

internal fun SavedDownload.playLabel() =
    if (resumeSeconds > 0.0) "Resume offline at ${clock(resumeSeconds)}" else "Play offline"

@Composable
internal fun AutomaticDownloadsDialog(settings: SeriesDownloads, save: (SeriesDownloads) -> Unit, dismiss: () -> Unit) {
    var limit by rememberSaveable { mutableIntStateOf(settings.limit.toInt()) }
    var specials by rememberSaveable { mutableStateOf(settings.specials) }
    var cleanup by rememberSaveable { mutableStateOf(settings.cleanupFinished) }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text("Automatic downloads") },
        text = {
            Column {
                ChoiceRow("Unwatched episodes to keep") {
                    (listOf(0, 2, 3, 5) + settings.limit.toInt()).distinct().sorted().forEach { count ->
                        FilterChip(selected = limit == count, onClick = { limit = count },
                            label = { Text(if (count == 0) "Off" else count.toString()) })
                    }
                }
                SettingsSwitch("Include specials", specials, limit > 0) { specials = it }
                SettingsSwitch("Remove watched downloads after replacement", cleanup, limit > 0) { cleanup = it }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                save(SeriesDownloads(limit.toUInt(), specials, cleanup))
                dismiss()
            }) { Text("Save") }
        },
        dismissButton = { TextButton(onClick = dismiss) { Text("Cancel") } },
    )
}
