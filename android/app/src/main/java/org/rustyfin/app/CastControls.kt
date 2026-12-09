package org.rustyfin.app

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.mediarouter.app.MediaRouteButton
import com.google.android.gms.cast.framework.CastButtonFactory

@Composable
internal fun CastRouteButton(sender: CastSender) {
    if (sender.context == null) return
    AndroidView(
        factory = { context ->
            MediaRouteButton(context).apply { CastButtonFactory.setUpMediaRouteButton(context, this) }
        },
        modifier = Modifier.size(48.dp),
    )
}

@Composable
internal fun CastControls(sender: CastSender) {
    if (!sender.routeSelected) return
    val playback = sender.playback
    val receiver = sender.receiverName
    Surface(color = Panel) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 16.dp, vertical = 4.dp)) {
            if (!sender.connected) LinearProgressIndicator(Modifier.fillMaxWidth())
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
                    Text(playback?.title?.name ?: (receiver ?: "Connecting to Jellyfin receiver"),
                        maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
                    if (playback != null) {
                        Text(when {
                            playback.confirmed -> "Casting to ${playback.receiver}"
                            playback.stalled -> "Receiver did not confirm playback"
                            else -> "Waiting for ${playback.receiver}"
                        },
                            color = Secondary, maxLines = 1, overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.bodySmall)
                    }
                }
                if (playback == null) TextButton(onClick = sender::disconnect) { Text("Disconnect") }
                else CastRouteButton(sender)
            }
            if (playback != null) {
                if (playback.duration > 0) {
                    var drag by remember(playback.title.key) { mutableStateOf<Float?>(null) }
                    val position = (playback.timelinePosition / playback.duration).coerceIn(0.0, 1.0).toFloat()
                    Slider(
                        value = drag ?: position,
                        onValueChange = { drag = it },
                        onValueChangeFinished = {
                            drag?.let { sender.seek(it * playback.duration) }
                            drag = null
                        },
                        enabled = sender.connected && playback.seekable,
                        modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Cast playback position" },
                    )
                }
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    TextButton(onClick = sender::togglePause, enabled = sender.connected && playback.confirmed) {
                        Text(if (playback.paused) "Resume casting" else "Pause casting")
                    }
                    TextButton(onClick = sender::stopPlayback, enabled = sender.connected) { Text("Stop playback") }
                }
            }
        }
    }
}
