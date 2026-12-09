package org.rustyfin.app

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.google.android.gms.cast.MediaStatus
import com.google.android.gms.cast.framework.CastContext
import com.google.android.gms.cast.framework.CastOptions
import com.google.android.gms.cast.framework.CastSession
import com.google.android.gms.cast.framework.OptionsProvider
import com.google.android.gms.cast.framework.SessionManagerListener
import com.google.android.gms.cast.framework.SessionProvider
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject
import org.rustyfin.bridge.BridgeException
import org.rustyfin.bridge.CastCommand
import org.rustyfin.bridge.CastLoad
import org.rustyfin.bridge.Title
import kotlin.coroutines.resume
import kotlin.math.abs

private const val JELLYFIN_RECEIVER = "F007D354"
private const val JELLYFIN_NAMESPACE = "urn:x-cast:com.connectsdk"

class RustyFinCastOptions : OptionsProvider {
    override fun getCastOptions(context: Context): CastOptions = CastOptions.Builder()
        .setReceiverApplicationId(JELLYFIN_RECEIVER)
        .setSupportedNamespaces(listOf(JELLYFIN_NAMESPACE))
        .setStopReceiverApplicationWhenEndingSession(true)
        .build()

    override fun getAdditionalSessionProviders(context: Context): List<SessionProvider>? = null
}

internal data class CastPlayback(
    val title: Title,
    val receiver: String,
    val position: Double,
    val duration: Double = 0.0,
    val paused: Boolean = false,
    val seekable: Boolean = false,
    val confirmed: Boolean = false,
    val stalled: Boolean = false,
    val pendingSeek: Double? = null,
) {
    val timelinePosition: Double get() = pendingSeek ?: position
}

internal class CastSender(
    private val app: Context,
    private val scope: CoroutineScope,
    private val alert: (String) -> Unit,
) : SessionManagerListener<CastSession> {
    private class Active(val title: Title, val request: CastLoad, val source: String) {
        val started = CompletableDeferred<Boolean>()
        var stopped: CompletableDeferred<Boolean>? = null
        var playbackId: String? = null
    }

    var context by mutableStateOf<CastContext?>(null)
        private set
    var playback by mutableStateOf<CastPlayback?>(null)
        private set
    var routeSelected by mutableStateOf(false)
        private set
    var connected by mutableStateOf(false)
        private set
    var receiverName by mutableStateOf<String?>(null)
        private set
    private var session: CastSession? = null
    private var confirmation: Job? = null
    private var seekTimeout: Job? = null
    private var active: Active? = null
    private var closed = false
    private val commands = Mutex()

    init {
        runCatching {
            CastContext.getSharedInstance(app, Dispatchers.IO.asExecutor()).addOnSuccessListener { cast ->
                if (!closed) {
                    context = cast
                    cast.sessionManager.addSessionManagerListener(this, CastSession::class.java)
                    cast.sessionManager.currentCastSession?.takeIf { it.isConnected }?.let(::confirm)
                }
            }
        }
    }

    fun receiver(): CastSession = session?.takeIf { connected && isJellyfin(it) }
        ?: throw BridgeException.Failed("Wait for the Jellyfin Cast receiver to connect.")

    suspend fun play(socket: CastSession, title: Title, request: CastLoad) {
        var retained = false
        try {
            commands.withLock {
                requireReceiver(socket)
                val previous = active
                if (previous != null) {
                    stop(socket, previous)
                } else if (socket.remoteMediaClient?.mediaStatus?.playerState in listOf(
                        MediaStatus.PLAYER_STATE_PLAYING, MediaStatus.PLAYER_STATE_PAUSED, MediaStatus.PLAYER_STATE_BUFFERING,
                    )) {
                    throw BridgeException.Failed("The receiver is already playing. Stop it before starting this title.")
                }
                send(socket, request, CastCommand.Identify)
                val current = Active(title, request, request.sourceId())
                active = current
                retained = true
                playback = CastPlayback(title, label(socket), request.startSeconds())
                try {
                    send(socket, request, CastCommand.PlayNow)
                    if (withTimeoutOrNull(15_000) { current.started.await() } != true) {
                        throw BridgeException.Failed("The receiver did not confirm playback. Check that it can reach the Jellyfin server.")
                    }
                } catch (e: BridgeException) {
                    if (active === current) playback = playback?.copy(stalled = true)
                    throw e
                }
            }
        } finally {
            if (!retained) request.close()
        }
    }

    fun togglePause() = control {
        val playing = playback?.takeIf { it.confirmed } ?: return@control
        send(receiver(), it.request, if (playing.paused) CastCommand.Unpause else CastCommand.Pause)
    }

    fun seek(seconds: Double) = control {
        val playing = playback?.takeIf { it.confirmed && it.seekable } ?: return@control
        if (seconds.isFinite()) {
            val position = seconds.coerceIn(0.0, playing.duration)
            seekTimeout?.cancel()
            playback = playing.copy(pendingSeek = position)
            try {
                send(receiver(), it.request, CastCommand.Seek(position))
            } catch (error: BridgeException) {
                playback = playback?.copy(pendingSeek = null)
                throw error
            }
            seekTimeout = scope.launch {
                delay(5_000)
                playback = playback?.copy(pendingSeek = null)
            }
        }
    }

    fun stopPlayback() = control { stop(receiver(), it) }

    fun disconnect() {
        context?.sessionManager?.endCurrentSession(true)
    }

    private fun control(command: suspend (Active) -> Unit) {
        scope.launch {
            try {
                commands.withLock { active?.let { command(it) } }
            } catch (e: BridgeException) {
                alert(e.message ?: "The Cast command failed.")
            }
        }
    }

    private suspend fun stop(socket: CastSession, current: Active) {
        val done = CompletableDeferred<Boolean>()
        current.stopped = done
        try {
            send(socket, current.request, CastCommand.Stop)
            if (withTimeoutOrNull(10_000) { done.await() } != true) {
                throw BridgeException.Failed("The receiver did not confirm Stop. Check the receiver or disconnect Cast.")
            }
        } finally {
            if (current.stopped === done) current.stopped = null
        }
    }

    private fun requireReceiver(socket: CastSession) {
        if (receiver() !== socket) throw BridgeException.Failed("The Cast receiver changed. Start playback again.")
    }

    private suspend fun send(socket: CastSession, request: CastLoad, command: CastCommand) {
        requireReceiver(socket)
        val payload = request.receiverMessage(label(socket), command)
        val sent = withTimeoutOrNull(5_000) {
            suspendCancellableCoroutine { completion ->
                val pending = try {
                    socket.sendMessage(JELLYFIN_NAMESPACE, payload)
                } catch (_: RuntimeException) {
                    completion.resume(false)
                    return@suspendCancellableCoroutine
                }
                pending.setResultCallback { status ->
                    if (completion.isActive) completion.resume(status.isSuccess)
                }
            }
        }
        if (sent != true) throw BridgeException.Failed("Could not send the command to the Jellyfin Cast receiver.")
    }

    private fun receive(socket: CastSession, message: String) {
        if (socket !== session || !connected) return
        val current = active ?: return
        val envelope = runCatching { JSONObject(message) }.getOrNull() ?: return
        val type = envelope.optString("type")
        if (type in listOf("connectionerror", "playbackerror", "error")) {
            current.started.complete(false)
            current.stopped?.complete(false)
            alert("The Jellyfin Cast receiver reported a playback error.")
            return
        }
        val report = envelope.optJSONObject("data")?.let(CastReceiverReport::read) ?: return
        if (!report.matches(current.title.key.id, current.source, current.playbackId)) return

        if (type == "playbackstop") {
            if (current.playbackId != null || current.started.isCompleted || current.stopped != null) {
                current.stopped?.complete(true)
                clearPlayback()
            }
            return
        }
        if (type !in listOf("playbackstart", "playbackprogress", "playstatechange")) return
        val previous = playback ?: return
        if (!previous.confirmed && report.edition != current.source) return
        current.playbackId = current.playbackId ?: report.playbackId
        val pending = previous.pendingSeek?.takeUnless { target ->
            report.position?.let { abs(it - target) <= 2.0 } == true
        }
        if (pending == null) seekTimeout?.cancel()
        playback = previous.copy(
            position = report.position ?: previous.position,
            pendingSeek = pending,
            duration = report.duration ?: previous.duration,
            paused = report.paused ?: previous.paused,
            seekable = report.seekable ?: previous.seekable,
            confirmed = true,
            stalled = false,
        )
        current.started.complete(true)
    }

    private fun label(socket: CastSession): String = socket.castDevice?.friendlyName ?: "Cast receiver"

    private fun isJellyfin(socket: CastSession): Boolean {
        val metadata = socket.applicationMetadata ?: return false
        return socket.isConnected && metadata.applicationId == JELLYFIN_RECEIVER &&
            metadata.isNamespaceSupported(JELLYFIN_NAMESPACE)
    }

    private fun clearPlayback() {
        val previous = active
        active = null
        seekTimeout?.cancel()
        playback = null
        previous?.started?.complete(false)
        previous?.stopped?.complete(false)
        previous?.request?.close()
    }

    private fun bind(socket: CastSession) {
        confirmation?.cancel()
        if (session !== socket) {
            removeCallback()
            clearPlayback()
            session = socket
        }
        routeSelected = true
        connected = false
    }

    private fun confirm(socket: CastSession) {
        bind(socket)
        confirmation = scope.launch {
            val matches = withTimeoutOrNull(8_000) {
                while (true) {
                    if (socket === session && isJellyfin(socket)) break
                    delay(150)
                }
                true
            } == true
            if (session !== socket) return@launch
            if (matches && runCatching {
                    socket.setMessageReceivedCallbacks(JELLYFIN_NAMESPACE) { _, _, message -> receive(socket, message) }
                }.isSuccess) {
                connected = true
                receiverName = label(socket)
            } else {
                reset(socket)
                context?.sessionManager?.endCurrentSession(false)
                alert("The Jellyfin Cast receiver could not be confirmed.")
            }
        }
    }

    private fun removeCallback() {
        runCatching { session?.removeMessageReceivedCallbacks(JELLYFIN_NAMESPACE) }
    }

    private fun reset(socket: CastSession) {
        if (session !== socket) return
        confirmation?.cancel()
        removeCallback()
        session = null
        connected = false
        routeSelected = false
        receiverName = null
        clearPlayback()
    }

    fun close() {
        closed = true
        context?.sessionManager?.removeSessionManagerListener(this, CastSession::class.java)
        session?.let(::reset)
    }

    override fun onSessionStarting(session: CastSession) = bind(session)
    override fun onSessionStarted(session: CastSession, sessionId: String) = confirm(session)
    override fun onSessionStartFailed(session: CastSession, error: Int) { reset(session) }
    override fun onSessionEnding(session: CastSession) { if (this.session === session) connected = false }
    override fun onSessionEnded(session: CastSession, error: Int) { reset(session) }
    override fun onSessionResuming(session: CastSession, sessionId: String) = bind(session)
    override fun onSessionResumed(session: CastSession, wasSuspended: Boolean) = confirm(session)
    override fun onSessionResumeFailed(session: CastSession, error: Int) { reset(session) }
    override fun onSessionSuspended(session: CastSession, reason: Int) { if (this.session === session) connected = false }
}
