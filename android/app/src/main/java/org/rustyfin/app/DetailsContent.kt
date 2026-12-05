package org.rustyfin.app

import android.graphics.Bitmap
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

private fun Details.metadata(): List<String> = buildList {
    val collection = title.kind == "BoxSet"
    val series = title.kind == "Series"
    add(when (title.kind) {
        "BoxSet" -> "Collection"
        "Series" -> "TV show"
        "MusicVideo" -> "Music video"
        else -> title.kind
    })
    title.year?.let { add(it.toString()) }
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
    val art = details.backdrop
    val backdrop by produceState<Bitmap?>(null, art?.key, details.offline) {
        value = art?.let { model.poster(it, wide = true, localOnly = details.offline) }
    }
    val theme = model.detailBackdropGeneration.takeUnless { details.offline || model.cast.routeSelected }
    val image = backdrop
    val copy = details.downloads.firstOrNull { it.ready } ?: model.downloadedCopy(title)
    val largeText = LocalDensity.current.fontScale >= 1.5f
    val artworkHero = (largeText || title.kind in listOf("Movie", "BoxSet", "Episode", "Series")) && image != null
    val metadata: @Composable () -> Unit = {
        Text(title.name, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineLarge)
        Text(details.metadata().joinToString(" · "), color = Secondary, style = MaterialTheme.typography.bodyMedium)
        if (details.offlineEpisodes > 0u) {
            Text("${details.offlineEpisodes} episode${if (details.offlineEpisodes == 1u) "" else "s"} offline",
                color = Available, style = MaterialTheme.typography.labelMedium)
        } else if (title.kind != "Person" && (copy != null || title.kind != "BoxSet")) AvailabilityTag(copy != null)
        if (model.profiles.size > 1) model.profiles.firstOrNull { it.key == title.key.origin }?.let {
            Text("Library · ${it.name}", style = MaterialTheme.typography.labelMedium, color = Secondary)
        }
    }
    if (artworkHero || theme != null) {
        Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).heightIn(min = 232.dp)) {
            if (theme != null) DetailThemeBackdrop(model, theme, Modifier.matchParentSize())
            else image?.let { Image(it.asImageBitmap(), null, Modifier.matchParentSize(), contentScale = ContentScale.Crop) }
            Box(Modifier.matchParentSize().background(Brush.verticalGradient(
                0f to Color.Transparent, .48f to Canvas.copy(alpha = .45f), 1f to Canvas.copy(alpha = .98f))))
            Column(Modifier.align(Alignment.BottomStart).padding(start = 16.dp, end = 16.dp, top = 68.dp, bottom = 12.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp)) { metadata() }
        }
    } else {
        val cover = title.takeIf { it.hasArtwork || copy != null } ?: details.children.firstOrNull { it.hasArtwork }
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

@Composable
internal fun DetailsProgress(runtime: Double?, position: Double) {
    if (runtime == null || runtime <= 0 || position <= 0) return
    val watched = position.coerceAtMost(runtime)
    val minutesLeft = kotlin.math.ceil((runtime - watched) / 60).toLong()
    Text("$minutesLeft min left", color = Secondary, style = MaterialTheme.typography.bodySmall)
    LinearProgressIndicator(progress = { (watched / runtime).toFloat() },
        modifier = Modifier.fillMaxWidth().height(4.dp))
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
                    Column(Modifier.widthIn(min = 96.dp, max = 180.dp).padding(12.dp)) {
                        Text(credit.name, style = MaterialTheme.typography.titleSmall)
                        credit.role?.let { Text(it, color = Secondary, style = MaterialTheme.typography.bodySmall) }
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
) {
    Surface(
        color = Panel, shape = RoundedCornerShape(8.dp), onClick = { model.open(child) },
        enabled = !model.busy, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
    ) {
        val stacked = LocalDensity.current.fontScale >= 1.5f
        val wide = child.hasBackdrop && (child.kind == "Episode" || !child.hasArtwork)
        val artwork: @Composable () -> Unit = {
            if (child.hasArtwork || child.hasBackdrop || download != null) {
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
            Text(child.name, style = MaterialTheme.typography.titleMedium)
            val metadata = listOfNotNull(
                child.episodeNumber(),
                child.year?.takeIf { child.kind == "Movie" }?.toString(),
                child.runtimeSeconds?.takeIf { child.kind != "Season" }?.let(::runtimeLabel),
                "Watched".takeIf { child.watched },
                child.resumeSeconds.takeIf { it > 0 && !child.watched && child.runtimeSeconds == null }?.let { "${clock(it)} watched" },
            )
            if (metadata.isNotEmpty()) Text(metadata.joinToString(" · "), color = Secondary, style = MaterialTheme.typography.bodySmall)
            if (!child.watched) DetailsProgress(child.runtimeSeconds, child.resumeSeconds)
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
