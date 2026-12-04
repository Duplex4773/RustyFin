package org.rustyfin.app

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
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
    if (theme != null || image != null) {
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val frame = Modifier.fillMaxWidth().height((maxWidth * (9f / 16f)).coerceAtMost(192.dp))
            if (theme != null) {
                DetailThemeBackdrop(model, theme, frame)
            } else if (image != null) {
                Image(
                    image.asImageBitmap(), null, frame.clip(RoundedCornerShape(12.dp)),
                    contentScale = ContentScale.Crop,
                )
            }
        }
    }
    val copy = details.downloads.firstOrNull { it.ready }
    val cover = when {
        title.hasArtwork || copy != null -> title
        title.kind in listOf("BoxSet", "Season") -> details.children.firstOrNull { it.hasArtwork }
        else -> null
    }
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        val ownCoverWithMemberArt = image != null && art?.key != title.key && title.hasArtwork
        if (theme == null && cover != null && (image == null || ownCoverWithMemberArt)) {
            Poster(
                model, cover, modifier = Modifier.width(72.dp).aspectRatio(2f / 3f),
                download = copy, localOnly = details.offline,
            )
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(title.name, Modifier.semantics { heading() },
                style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
            Text(details.metadata().joinToString(" · "),
                color = Secondary, style = MaterialTheme.typography.bodyMedium)
            if (details.offline) Text("Offline", color = Secondary, style = MaterialTheme.typography.labelMedium)
            if (model.profiles.size > 1) {
                model.profiles.firstOrNull { it.key == title.key.origin }?.let {
                    Text("Library · ${it.name}", style = MaterialTheme.typography.labelMedium, color = Secondary)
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
        Row(
            Modifier.padding(10.dp), horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (child.hasArtwork || child.hasBackdrop || download != null) {
                val wide = child.hasBackdrop && (child.kind == "Episode" || !child.hasArtwork)
                Poster(
                    model, child, wide = wide,
                    modifier = if (wide) Modifier.size(78.dp, 44.dp) else Modifier.size(40.dp, 60.dp),
                    download = download.takeUnless { wide || (child.kind == "Season" && child.hasArtwork) },
                    localOnly = offline,
                )
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(child.name, style = MaterialTheme.typography.titleSmall)
                val metadata = listOfNotNull(
                    child.indexNumber?.takeIf { child.kind == "Episode" }?.let { "Episode $it" },
                    child.year?.takeIf { child.kind == "Movie" }?.toString(),
                    child.runtimeSeconds?.takeIf { child.kind != "Season" }?.let(::runtimeLabel),
                    availability,
                )
                if (metadata.isNotEmpty()) {
                    Text(metadata.joinToString(" · "), color = Secondary, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}
