package org.rustyfin.app

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.rustyfin.bridge.Details
import org.rustyfin.bridge.SettingsChange
import org.rustyfin.bridge.Title

internal data class FilmProgress(val watched: Boolean, val seconds: Double, val runtime: Double?) {
    val fraction get() = if (watched) 1f else runtime?.takeIf { it > 0 }
        ?.let { (seconds / it).toFloat().coerceIn(0f, 1f) } ?: 0f
}

internal fun remainingTime(films: List<FilmProgress>): Double? {
    val pending = films.filterNot { it.watched }
    if (pending.isEmpty() || pending.any { (it.runtime ?: 0.0) <= 0 }) return null
    return pending.sumOf { (requireNotNull(it.runtime) - it.seconds).coerceAtLeast(0.0) }
}

@Composable
private fun CollectionProgress(members: List<Title>) {
    val films = members.filter { it.kind == "Movie" }
    val progress = films.map { FilmProgress(it.watched, it.resumeSeconds, it.runtimeSeconds) }
    val years = films.mapNotNull { it.year }.distinct().sorted()
    val summary = listOfNotNull(
        when (films.size) { 0 -> "${members.size} titles"; 1 -> "1 film"; else -> "${films.size} films" },
        years.firstOrNull()?.let { if (years.size == 1) it.toString() else "$it–${years.last()}" },
        "${films.count { it.watched }} watched".takeIf { films.isNotEmpty() },
        remainingTime(progress)?.let { "${runtimeLabel(it)} left" },
    )
    Text(summary.joinToString(" · "), style = MaterialTheme.typography.bodySmall, color = Secondary)
    if (progress.isNotEmpty()) ProgressLine(progress.map { it.fraction }.average().toFloat())
}

@Composable
internal fun CollectionCover(model: PhoneModel, title: Title, open: () -> Unit) {
    val offline = model.libraryOffline
    val summary = rememberSummary(model, title, offline)
    val logo = if (model.destinations.settings?.showLogos != false && title.hasLogo)
        rememberArt(model, title, false, offline, logo = true) else null
    val cover = title.takeIf { it.hasBackdrop || it.hasArtwork }
        ?: summary?.members?.firstOrNull { it.hasBackdrop || it.hasArtwork } ?: title
    Column(Modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium)
        .clickable(enabled = !model.busy, role = Role.Button, onClickLabel = "Open collection", onClick = open),
        verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(Modifier.fillMaxWidth().padding(top = 2.dp)) {
            Box(Modifier.fillMaxWidth().padding(horizontal = 18.dp).height(26.dp).background(Selected, MaterialTheme.shapes.small))
            Box(Modifier.fillMaxWidth().padding(top = 5.dp, start = 9.dp, end = 9.dp).height(26.dp)
                .background(Raised, MaterialTheme.shapes.small))
            Box(Modifier.padding(top = 10.dp)) {
                Poster(model, cover, true, Modifier.fillMaxWidth().aspectRatio(2.16f), localOnly = offline)
                FormatBadge(model, title, summary = summary)
                if (logo != null) Image(logo.asImageBitmap(), null, Modifier.align(Alignment.BottomStart)
                    .padding(10.dp).width(148.dp).height(50.dp), contentScale = ContentScale.Fit)
            }
        }
        Text(title.name, style = MaterialTheme.typography.titleLarge, maxLines = 3, overflow = TextOverflow.Ellipsis)
        summary?.let { CollectionProgress(it.members) }
    }
}

@Composable
internal fun CollectionScreen(model: PhoneModel, details: Details) {
    val title = details.title
    val prefs = model.destinations.settings
    val spotlight = prefs?.collectionSpotlight == true
    val members = details.children
    // Core has already sorted the full lineup by release on the owning server.
    val queue = members.filter { it.kind == "Movie" }.mapNotNull {
        if (details.offline) model.downloadedCopy(it)?.title else it
    }.filterNot { it.watched }
    val selectedId = model.selectedChild(title.key)
    val selected = members.firstOrNull { it.key.id == selectedId } ?: queue.firstOrNull() ?: members.firstOrNull()
    val state = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val landscape = LocalConfiguration.current.screenWidthDp > LocalConfiguration.current.screenHeightDp
    val large = LocalDensity.current.fontScale > 1.35f
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        DestinationHeader(title.name, model::closeDetails) {
            if (!details.offline) CastRouteButton(model.cast)
        }
        LazyColumn(Modifier.weight(1f), state = state, contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)) {
            item("collection") {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    CollectionProgress(members)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf("Release timeline", "Film spotlight").forEachIndexed { index, name ->
                            FilterChip(selected = spotlight == (index == 1),
                                enabled = prefs != null && !model.destinations.settingsBusy,
                                onClick = { model.destinations.save(SettingsChange.CollectionSpotlight(index == 1)) },
                                label = { Text(name) })
                        }
                    }
                    if (spotlight && selected != null) {
                        Text("Film ${members.indexOfFirst { it.key == selected.key } + 1} of ${members.size}",
                            style = MaterialTheme.typography.labelLarge, color = Secondary)
                        FilmCard(model, selected, details.offline, highlighted = true, wide = landscape && !large)
                    } else {
                        DetailsHeader(model, details)
                        details.overview?.takeIf { it.isNotBlank() }?.let { DetailsSynopsis(it) }
                    }
                    if (queue.isNotEmpty()) {
                        val next = queue.first()
                        Text("Next in release order · ${next.name}", style = MaterialTheme.typography.bodyMedium)
                        OutlinedButton(onClick = { model.playCollection(queue) }, enabled = !model.busy,
                            modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)) {
                            Text(if (next.resumeSeconds > 0 || members.any { it.watched }) "Continue collection" else "Start collection")
                        }
                    }
                    if (!details.offline) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        TextButton(onClick = { model.favourite(title) }, enabled = !model.busy) {
                            Text(if (title.favourite) "Remove favourite" else "Favourite")
                        }
                        if (members.isNotEmpty()) TextButton(onClick = { model.queueDownload() }, enabled = !model.busy) {
                            Text("Save all offline")
                        }
                    }
                    if (members.isEmpty()) Text("No titles in this collection", color = Secondary)
                    else Text(if (spotlight) "Select a film" else "Release timeline",
                        Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
                }
            }
            itemsIndexed(members, key = { _, film -> "film:${film.key.id}" }) { index, film ->
                val current = selected?.key == film.key
                if (spotlight) {
                    Surface(color = if (current) Selected else Panel, shape = MaterialTheme.shapes.medium,
                        modifier = Modifier.fillMaxWidth().semantics { this.selected = current },
                        onClick = {
                            model.selectChild(title.key, film)
                            scope.launch { state.scrollToItem(0) }
                        }) {
                        Row(Modifier.padding(10.dp).heightIn(min = 56.dp), verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            if (!large) Poster(model, film, true, Modifier.size(96.dp, 56.dp), localOnly = details.offline)
                            Column(Modifier.weight(1f)) {
                                Text("${index + 1} · ${film.name}", style = MaterialTheme.typography.titleMedium)
                                FilmMetadata(model, film)
                            }
                        }
                    }
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text(film.releaseDate ?: film.year?.toString() ?: "Release date unknown",
                                style = MaterialTheme.typography.labelLarge, color = Secondary)
                            HorizontalDivider(Modifier.weight(1f), color = Selected)
                        }
                        FilmCard(model, film, details.offline, highlighted = false, wide = landscape && !large)
                    }
                }
            }
        }
    }
}

@Composable
private fun FilmMetadata(model: PhoneModel, film: Title) {
    val label = listOfNotNull(film.yearRating(model), film.runtimeSeconds?.let(::runtimeLabel),
        if (film.watched) "Watched" else if (film.resumeSeconds > 0) "At ${clock(film.resumeSeconds)}" else null)
        .joinToString(" · ")
    if (label.isNotBlank()) Text(label, style = MaterialTheme.typography.bodySmall, color = Secondary)
    val progress = FilmProgress(film.watched, film.resumeSeconds, film.runtimeSeconds)
    if (progress.fraction > 0) ProgressLine(progress.fraction, Modifier.padding(top = 6.dp))
}

@Composable
private fun FilmCard(model: PhoneModel, film: Title, offline: Boolean, highlighted: Boolean, wide: Boolean) {
    val saved = model.downloadedCopy(film)
    val localFilm = if (offline) saved?.title ?: film else film
    val art: @Composable (Modifier) -> Unit = { modifier ->
        Box(modifier.aspectRatio(16f / 9f)) {
            if (highlighted && film.hasBackdrop) {
                val image = rememberArt(model, film, true, offline)
                CinemaBackdrop(image, rememberPalette(model, image), model.destinations.settings, Modifier.matchParentSize(), motionAllowed(model))
            } else Poster(model, film, true, Modifier.matchParentSize(), localOnly = offline)
            FormatBadge(model, film, local = offline)
        }
    }
    val caption: @Composable (Modifier) -> Unit = { modifier ->
        Column(modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(7.dp)) {
            Text(film.name, style = MaterialTheme.typography.titleLarge)
            FilmMetadata(model, localFilm)
            film.synopsis?.takeIf { it.isNotBlank() }?.let {
                Text(it, style = MaterialTheme.typography.bodyMedium, maxLines = 4, overflow = TextOverflow.Ellipsis)
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (film.kind == "Movie" && (!offline || saved != null)) Button(
                    onClick = { if (offline && saved != null) model.playDownload(saved) else model.resumeFromDiscover(film) },
                    enabled = !model.busy, modifier = Modifier.semantics { contentDescription = "Play selected film ${film.name}" }) {
                    Text(if (localFilm.resumeSeconds > 0) "Resume at ${clock(localFilm.resumeSeconds)}" else "Play film")
                }
                TextButton(onClick = { model.open(film) }, enabled = !model.busy) { Text("Details") }
            }
        }
    }
    Surface(color = Panel, shape = MaterialTheme.shapes.medium) {
        if (wide) Row { art(Modifier.weight(1f)); caption(Modifier.weight(1f)) }
        else Column { art(Modifier.fillMaxWidth()); caption(Modifier.fillMaxWidth()) }
    }
}
