package org.rustyfin.app

import org.json.JSONObject

private const val TICKS_PER_SECOND = 10_000_000.0

internal data class CastReceiverReport(
    val itemId: String,
    val edition: String?,
    val playbackId: String?,
    val position: Double?,
    val duration: Double?,
    val paused: Boolean?,
    val seekable: Boolean?,
) {
    fun matches(item: String, source: String, session: String?) =
        itemId == item && (edition == null || edition == source) &&
            (session == null || playbackId == null || playbackId == session)

    companion object {
        fun read(data: JSONObject): CastReceiverReport? {
            val nowPlaying = data.optJSONObject("NowPlayingItem")
            val state = data.optJSONObject("PlayState") ?: return null
            val itemId = nowPlaying?.text("Id") ?: data.text("ItemId") ?: return null
            return CastReceiverReport(
                itemId = itemId,
                edition = state.text("MediaSourceId"),
                playbackId = state.text("PlaySessionId"),
                position = state.optLong("PositionTicks", -1).takeIf { it >= 0 }?.div(TICKS_PER_SECOND),
                duration = nowPlaying?.optLong("RunTimeTicks", 0)?.takeIf { it > 0 }?.div(TICKS_PER_SECOND),
                paused = state.opt("IsPaused") as? Boolean,
                seekable = state.opt("CanSeek") as? Boolean,
            )
        }

        private fun JSONObject.text(key: String): String? = (opt(key) as? String)?.takeIf(String::isNotBlank)
    }
}
