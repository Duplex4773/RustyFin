package org.rustyfin.app

import android.graphics.Bitmap
import androidx.compose.foundation.border
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.rustyfin.bridge.Details
import org.rustyfin.bridge.SavedDownload
import org.rustyfin.bridge.Title

internal fun runtimeLabel(seconds: Double): String {
    val minutes = (seconds / 60).toLong().coerceAtLeast(1)
    val hours = minutes / 60
    return when {
        hours == 0L -> "$minutes min"
        minutes % 60 == 0L -> "$hours h"
        else -> "$hours h ${minutes % 60} min"
    }
}

private fun countLabel(count: Int, singular: String, plural: String): String =
    if (count == 1) "1 $singular" else "$count $plural"

private fun Details.metadata(model: PhoneModel): List<String> = buildList {
    val collection = title.kind == "BoxSet"
    val series = title.kind == "Series"
    add(when (title.kind) {
        "BoxSet" -> "Collection"
        "Series" -> "TV show"
        "MusicVideo" -> "Music video"
        else -> title.kind
    })
    title.yearRating(model)?.let(::add)
    officialRating?.trim()?.takeIf { it.isNotEmpty() }?.let(::add)
    when {
        series -> {
            val seasons = children.count { it.kind == "Season" && it.indexNumber != 0u }
            val episodes = children.count { it.kind == "Episode" }
            if (seasons > 0) add(countLabel(seasons, "season", "seasons"))
            else if (episodes > 0) add(countLabel(episodes, "episode", "episodes"))
            title.runtimeSeconds?.let { add("${runtimeLabel(it)} per episode") }
        }
        collection -> {
            if (children.isNotEmpty()) add(countLabel(children.size, "title", "titles"))
            if (!offline && children.isNotEmpty() && children.all { it.kind == "Movie" && it.runtimeSeconds != null }) {
                add("${runtimeLabel(children.sumOf { it.runtimeSeconds ?: 0.0 })} total")
            }
        }
        title.kind in listOf("Movie", "Episode", "Video", "MusicVideo") ->
            title.runtimeSeconds?.let { add(runtimeLabel(it)) }
    }
    addAll(genres.map(String::trim).filter(String::isNotEmpty).distinct().take(2))
}

@Composable
internal fun DetailsHeader(model: PhoneModel, details: Details) {
    val title = details.title
    val art = details.backdrop?.takeUnless { it.maskPreview(details.hideUnwatchedPreviews) }
    val theme = model.detailBackdropGeneration.takeUnless { details.offline || model.cast.routeSelected }
    val image = if (theme == null) rememberArt(model, art, true, details.offline) else null
    val palette = rememberPalette(model, image)
    val copy = details.downloads.firstOrNull { it.ready } ?: model.downloadedCopy(title)
    val largeText = LocalDensity.current.fontScale >= 1.5f
    val artworkHero = (largeText || title.kind in listOf("Movie", "BoxSet", "Episode", "Series")) && image != null
    val metadata: @Composable () -> Unit = {
        Text(title.name, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineLarge)
        val summary = details.metadata(model).joinToString(" · ")
        if (palette == null) {
            Text(summary, color = Secondary, style = MaterialTheme.typography.bodyMedium)
        } else {
            Surface(color = Color(palette.surfaceArgb.toInt()), shape = MaterialTheme.shapes.extraSmall) {
                Text(summary, Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                    color = Color(palette.accentArgb.toInt()), style = MaterialTheme.typography.bodyMedium)
            }
        }
        if (details.offlineEpisodes > 0u) {
            Text("${details.offlineEpisodes} episode${if (details.offlineEpisodes == 1u) "" else "s"} offline",
                color = Available, style = MaterialTheme.typography.labelMedium)
        } else if (title.kind != "Person" && (copy != null || title.kind != "BoxSet")) AvailabilityTag(copy != null)
        if (model.profiles.size > 1) model.profiles.firstOrNull { it.key == title.key.origin }?.let {
            Text("Library · ${it.name}", style = MaterialTheme.typography.labelMedium, color = Secondary)
        }
    }
    if (artworkHero || theme != null) {
        Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).heightIn(min = 248.dp)) {
            if (theme != null) DetailThemeBackdrop(model, theme, Modifier.matchParentSize())
            else CinemaBackdrop(image, palette, model.destinations.settings, Modifier.matchParentSize(), motionAllowed(model))
            Column(Modifier.align(Alignment.BottomStart).fillMaxWidth()
                .background(Brush.verticalGradient(0f to Color.Transparent, .33f to Color.Black.copy(alpha = .63f),
                    1f to Canvas.copy(alpha = .94f)))
                .padding(start = 16.dp, end = 16.dp, top = 94.dp, bottom = 12.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp)) { metadata() }
        }
    } else {
        val cover = title.takeIf { it.hasArtwork || copy != null } ?: details.children.firstOrNull { it.hasArtwork && !it.maskPreview(details.hideUnwatchedPreviews) }
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
            if (cover != null) Poster(model, cover, modifier = Modifier.width(
                if (LocalDensity.current.fontScale > 1.4f) 64.dp else 96.dp).aspectRatio(2f / 3f),
                download = copy, localOnly = details.offline)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) { metadata() }
        }
    }
}

internal fun Title.episodeNumber(): String? = indexNumber?.takeIf { kind == "Episode" }?.let { episode ->
    seasonNumber?.let { "S$it · E$episode" } ?: "Episode $episode"
}

internal fun Title.maskPreview(enabled: Boolean) =
    enabled && kind == "Episode" && !watched && resumeSeconds <= 0

@Composable
internal fun ChapterStrip(model: PhoneModel, details: Details, edition: String?, enabled: Boolean, play: (UInt) -> Unit) {
    val chapters = remember(details.chapters) { details.chapters.sortedBy { it.position } }
    val current = chapters.indexOfLast { details.resumeSeconds > 0 && it.position <= details.resumeSeconds }
    val state = rememberLazyListState(initialFirstVisibleItemIndex = current.coerceAtLeast(0))
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Chapters", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
        LazyRow(state = state, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            items(chapters, key = { it.index.toLong() }) { cue ->
                val active = current >= 0 && cue.index == chapters[current].index
                val shape = MaterialTheme.shapes.medium
                Surface(onClick = { play(cue.index) }, enabled = enabled, shape = shape, color = Panel,
                    modifier = Modifier.width(if (LocalDensity.current.fontScale >= 1.5f) 188.dp else 148.dp)) {
                    Column {
                        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).background(Raised)) {
                            if (cue.hasImage) {
                                val image by produceState<Bitmap?>(null, details.title.key, cue.index, edition, details.offline) {
                                    value = null
                                    value = model.chapterArtwork(details.title.key, cue.index, edition, details.offline)
                                }
                                image?.let { Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
                            }
                            Text(clock(cue.position), Modifier.align(Alignment.BottomStart).padding(6.dp)
                                .background(Canvas.copy(alpha = .9f), shape).padding(horizontal = 6.dp, vertical = 2.dp),
                                color = Color.White, style = MaterialTheme.typography.labelMedium)
                        }
                        Column(Modifier.padding(10.dp)) {
                            Text(cue.name?.takeIf { it.isNotBlank() } ?: "Chapter ${cue.index + 1u}",
                                style = MaterialTheme.typography.titleSmall)
                            if (active) {
                                Text("Current chapter", color = Secondary, style = MaterialTheme.typography.labelSmall)
                                cue.resumeProgress?.let { progress ->
                                    LinearProgressIndicator(progress = { progress },
                                        modifier = Modifier.fillMaxWidth().height(4.dp))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun SeasonPicker(model: PhoneModel, seasons: List<Title>, current: Title, offline: Boolean, select: (Title) -> Unit) {
    val state = rememberLazyListState(initialFirstVisibleItemIndex = seasons.indexOf(current).coerceAtLeast(0))
    Text("Seasons", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
    LazyRow(state = state, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        items(seasons, key = { it.key.id }) { season ->
            val selected = season.key == current.key
            val shape = MaterialTheme.shapes.medium
            Column(Modifier.width(if (LocalDensity.current.fontScale >= 1.5f) 136.dp else 100.dp)
                .clip(shape).background(Panel)
                .then(if (selected) Modifier.border(2.dp, MaterialTheme.colorScheme.primary, shape) else Modifier)
                .selectable(selected = selected, role = Role.Tab, onClick = { select(season) })) {
                if (season.hasArtwork || season.hasBackdrop) {
                    Poster(model, season, wide = !season.hasArtwork, localOnly = offline,
                        modifier = Modifier.fillMaxWidth().aspectRatio(2f / 3f))
                } else Box(Modifier.fillMaxWidth().aspectRatio(2f / 3f).background(Raised), contentAlignment = Alignment.Center) {
                    Text(listOfNotNull(season.name, season.year?.toString()).joinToString(" · "),
                        Modifier.padding(6.dp), style = MaterialTheme.typography.bodyMedium, color = Secondary)
                }
                Text(season.name, Modifier.padding(10.dp), style = MaterialTheme.typography.titleSmall)
            }
        }
    }
}

@Composable
internal fun NextEpisode(model: PhoneModel, details: Details, next: Title) {
    val masked = next.maskPreview(details.hideUnwatchedPreviews)
    val label = when {
        details.offline && next.resumeSeconds > 0 -> "Resume offline at ${clock(next.resumeSeconds)}"
        details.offline -> "Play offline"
        next.resumeSeconds > 0 -> "Resume episode at ${clock(next.resumeSeconds)}"
        else -> "Play next episode"
    }
    Surface(color = Panel, shape = MaterialTheme.shapes.large) {
        Column(Modifier.fillMaxWidth()) {
            if (!masked && (next.hasBackdrop || next.hasArtwork)) {
                Poster(model, next, wide = next.hasBackdrop, localOnly = details.offline,
                    modifier = Modifier.fillMaxWidth().aspectRatio(2.5f))
            }
            Column(Modifier.fillMaxWidth().padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("Next up", Modifier.semantics { heading() }, style = MaterialTheme.typography.labelLarge, color = Secondary)
                Text(listOfNotNull(next.episodeNumber(), next.name.takeUnless { masked }).joinToString(" · ")
                    .ifEmpty { "Next episode" }, style = MaterialTheme.typography.titleLarge)
                if (next.episodeProgress > 0f && !next.watched)
                    DetailsProgress(next.runtimeSeconds, next.resumeSeconds, next.episodeProgress)
                else next.runtimeSeconds?.let { Text(runtimeLabel(it), color = Secondary) }
                LightButton(label, enabled = !model.busy) { model.playSeriesEpisode(next) }
            }
        }
    }
}

@Composable
internal fun DetailsProgress(runtime: Double?, position: Double, episodeFraction: Float? = null) {
    val progress = episodeFraction ?: runtime?.takeIf { it > 0.0 }?.let {
        (position / it).coerceIn(0.0, 1.0).toFloat()
    } ?: return
    if (progress <= 0f) return
    if (runtime != null && runtime > 0.0 && position > 0.0) {
        val minutesLeft = kotlin.math.ceil((runtime - position.coerceAtMost(runtime)) / 60).toLong()
        Text("$minutesLeft min left", color = Secondary, style = MaterialTheme.typography.bodySmall)
    }
    ProgressLine(progress)
}

@Composable
internal fun RelatedTitles(model: PhoneModel, titles: List<Title>, failed: Boolean, retry: () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("More like this", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
        if (failed) {
            TextButton(onClick = retry) { Text("Retry similar titles") }
        } else LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            items(titles, key = { it.key.id }) { title ->
                Surface(onClick = { model.open(title) }, enabled = !model.busy,
                    modifier = Modifier.width(if (LocalDensity.current.fontScale >= 1.5f) 168.dp else 120.dp),
                    shape = MaterialTheme.shapes.medium, color = Panel) {
                    Column {
                        Poster(model, title, modifier = Modifier.fillMaxWidth().aspectRatio(2f / 3f))
                        Column(Modifier.padding(8.dp)) {
                            Text(title.name, style = MaterialTheme.typography.titleSmall)
                            title.year?.let { Text(it.toString(), color = Secondary, style = MaterialTheme.typography.bodySmall) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun CreditsRow(model: PhoneModel, details: Details) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Cast & crew", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(details.credits) { credit ->
                Surface(onClick = { model.open(credit.key) }, enabled = !model.busy, color = Panel,
                    shape = MaterialTheme.shapes.medium) {
                    Column(Modifier.width(if (LocalDensity.current.fontScale >= 1.5f) 148.dp else 106.dp)) {
                        if (credit.hasPortrait) {
                            val portrait by produceState<Bitmap?>(null, credit.key) { value = model.portrait(credit.key) }
                            Box(Modifier.fillMaxWidth().aspectRatio(1f).background(Raised)) {
                                portrait?.let { Image(it.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
                            }
                        }
                        Column(Modifier.padding(10.dp)) {
                            Text(credit.name, style = MaterialTheme.typography.titleSmall)
                            credit.role?.let { Text(it, color = Secondary, style = MaterialTheme.typography.bodySmall) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun DetailsSynopsis(overview: String) {
    var expanded by rememberSaveable(overview) { mutableStateOf(false) }
    var overflow by remember(overview) { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("Synopsis", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
        Text(
            overview, color = Secondary, style = MaterialTheme.typography.bodyMedium,
            maxLines = if (expanded) Int.MAX_VALUE else 4, overflow = TextOverflow.Ellipsis,
            onTextLayout = { if (!expanded) overflow = it.hasVisualOverflow },
        )
        if (expanded || overflow) {
            TextButton(onClick = { expanded = !expanded }) { Text(if (expanded) "Show less" else "Read more") }
        }
    }
}

@Composable
internal fun DetailsChildRow(
    model: PhoneModel,
    child: Title,
    download: SavedDownload?,
    offline: Boolean,
    availability: String?,
    hidePreview: Boolean = false,
    tint: Color? = null,
) {
    Surface(
        color = tint?.let { androidx.compose.ui.graphics.lerp(Panel, it, .14f) } ?: Panel,
        shape = RoundedCornerShape(8.dp), onClick = { model.open(child) },
        enabled = !model.busy, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
    ) {
        val stacked = LocalDensity.current.fontScale >= 1.5f
        val wide = child.hasBackdrop && (child.kind == "Episode" || !child.hasArtwork)
        val artwork: @Composable () -> Unit = {
            if (!hidePreview && (child.hasArtwork || child.hasBackdrop || download != null)) {
                val bounds = when {
                    stacked && wide -> Modifier.fillMaxWidth().aspectRatio(16f / 9f)
                    wide -> Modifier.size(96.dp, 54.dp)
                    else -> Modifier.size(48.dp, 72.dp)
                }
                Poster(model, child, wide = wide, modifier = bounds,
                    download = download.takeUnless { wide || (child.kind == "Season" && child.hasArtwork) },
                    localOnly = offline)
            }
        }
        val caption: @Composable () -> Unit = {
            Text(if (hidePreview) child.episodeNumber() ?: "Unwatched episode" else child.name, style = MaterialTheme.typography.titleMedium)
            val metadata = listOfNotNull(
                child.episodeNumber().takeUnless { hidePreview },
                child.year?.takeIf { child.kind == "Movie" }?.toString(),
                child.runtimeSeconds?.takeIf { child.kind != "Season" }?.let(::runtimeLabel),
                "Watched".takeIf { child.watched },
                child.resumeSeconds.takeIf { it > 0 && !child.watched && child.runtimeSeconds == null }?.let { "${clock(it)} watched" },
            )
            if (metadata.isNotEmpty()) Text(metadata.joinToString(" · "), color = Secondary, style = MaterialTheme.typography.bodySmall)
            if (!hidePreview && child.kind == "Episode") {
                child.synopsis?.takeIf { it.isNotBlank() }?.let {
                    Text(it, style = MaterialTheme.typography.bodySmall, color = Secondary,
                        maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                FormatBadge(model, child, local = offline)
            }
            if (!child.watched) DetailsProgress(child.runtimeSeconds, child.resumeSeconds,
                child.episodeProgress.takeIf { child.kind == "Episode" })
            if (availability != null || download != null) AvailabilityTag(download != null)
        }
        if (stacked) Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            artwork()
            caption()
        } else Row(Modifier.padding(10.dp), horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically) {
            artwork()
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) { caption() }
        }
    }
}

@Composable
internal fun SeasonHighlights(model: PhoneModel, details: Details, season: Title?, episodes: List<Title>,
    local: Boolean, tint: Color?) {
    val next = details.nextEpisode
    val index = episodes.indexOfFirst { it.key == next?.key }
    val opener = episodes.first()
    val preview = season != null && index < 0 && next != null
    val start = if (preview) 1 else (index + 1).coerceAtLeast(0)
    val upcoming = when {
        index >= 0 && details.following.isNotEmpty() -> details.following.take(3)
        else -> episodes.drop(start).take(3)
    }
    val surface = tint?.let { androidx.compose.ui.graphics.lerp(Panel, it, .22f) } ?: Panel
    val size = androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        val watched = episodes.count { it.watched }
        Text("Season progress · $watched of ${episodes.size} watched", style = MaterialTheme.typography.labelLarge)
        ProgressLine(episodes.map { if (it.watched) 1f else it.episodeProgress }.average().toFloat())
        if (preview) {
            Surface(color = surface, shape = MaterialTheme.shapes.medium) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Season opener", color = Secondary, style = MaterialTheme.typography.labelLarge)
                    if (!opener.maskPreview(details.hideUnwatchedPreviews)) {
                        if (opener.hasBackdrop) Poster(model, opener, true, Modifier.fillMaxWidth().aspectRatio(2.6f), localOnly = local)
                        Text(opener.name, style = MaterialTheme.typography.titleMedium)
                    }
                    val copy = model.downloadedCopy(opener)
                    TextButton(onClick = {
                        if (local && copy != null) model.playDownload(copy) else model.playSeriesEpisode(opener)
                    }, enabled = !model.busy && (!local || copy != null)) {
                        Text("Play ${opener.episodeNumber() ?: "season opener"} instead")
                    }
                }
            }
        }
        if (upcoming.isNotEmpty()) {
            Text("Up next", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
            key(season?.key) {
                LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(upcoming, key = { it.key.id }) { episode ->
                        val masked = episode.maskPreview(details.hideUnwatchedPreviews)
                        Surface(color = surface, shape = MaterialTheme.shapes.medium, enabled = !model.busy,
                            modifier = Modifier.width((size.dp - 52.dp).coerceAtMost(
                                if (LocalDensity.current.fontScale > 1.3f) 242.dp else 174.dp)),
                            onClick = { model.open(episode) }) {
                            Column(Modifier.heightIn(min = 56.dp)) {
                                if (!masked && episode.hasBackdrop) Poster(model, episode, true, localOnly = local)
                                Text(listOfNotNull(episode.episodeNumber(), episode.name.takeUnless { masked })
                                    .joinToString(" · "), Modifier.padding(10.dp), style = MaterialTheme.typography.titleSmall,
                                    maxLines = 3, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            }
        }
        Text("All episodes", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
    }
}
