package org.rustyfin.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import org.rustyfin.bridge.ChapterCue
import org.rustyfin.bridge.PlaybackBufferRange
import kotlin.math.abs

internal fun ChapterCue.label(index: Int): String = name?.takeIf { it.isNotBlank() } ?: "Chapter ${index + 1}"

private val ThumbRadius = 9.dp
internal data class SeekPreview(val seconds: Double, val cancel: Boolean)

@Composable
internal fun PlaybackTimeline(
    duration: Double,
    position: Double,
    bufferedRanges: List<PlaybackBufferRange>,
    chapters: List<ChapterCue>,
    seekable: Boolean,
    showChapter: Boolean,
    onSeek: (Double) -> Unit,
    onSkip: (Double) -> Unit,
    onPreview: (SeekPreview?) -> Unit,
) {
    val rangeEnd = duration.takeIf { it > 0.0 } ?: 1.0
    var draft by remember { mutableStateOf<Double?>(null) }
    val scrubbing = draft != null
    val displayed = (draft ?: position).coerceIn(0.0, if (duration > 0.0) duration else Double.MAX_VALUE)
    val sliderValue = if (duration > 0.0) displayed.toFloat() else 0f
    val sliderRange = 0f..rangeEnd.toFloat()
    val elapsed = clock(displayed)
    val chapterIndex = chapters.indexOfLast { it.position <= displayed }
    val chapter = chapters.getOrNull(chapterIndex)?.label(chapterIndex)
    val clockStyle = MaterialTheme.typography.labelMedium.copy(fontFamily = technical, fontFeatureSettings = "tnum")
    val interactions = remember { MutableInteractionSource() }
    val hasFocus by interactions.collectIsFocusedAsState()
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val currentDuration by rememberUpdatedState(duration)
    val currentPosition by rememberUpdatedState(position)
    val commitSeek by rememberUpdatedState(onSeek)
    val previewSeek by rememberUpdatedState(onPreview)
    val haptics = LocalHapticFeedback.current
    val clockBackground = Modifier.background(PlayerColors.clock, CircleShape)
        .padding(horizontal = 8.dp, vertical = 2.dp)

    Column {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 2.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(elapsed, clockBackground, color = PrimaryText, maxLines = 1, style = clockStyle)
            Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                if (showChapter && chapter != null) {
                    Text(
                        chapter, Modifier.background(PlayerColors.clock, CircleShape)
                            .padding(horizontal = 10.dp, vertical = 2.dp).clearAndSetSemantics {},
                        color = Secondary, style = MaterialTheme.typography.labelMedium,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            if (duration > 0) {
                Text("−${clock(duration - displayed)}", clockBackground, color = PrimaryText,
                    maxLines = 1, style = clockStyle)
            }
        }
        TimelineTrack(
            rangeEnd, sliderValue.toDouble(), bufferedRanges, chapters, rtl, scrubbing, hasFocus, seekable,
            Modifier.fillMaxWidth().height(48.dp)
                .onPreviewKeyEvent { event ->
                    if (!seekable || (event.key != Key.DirectionLeft && event.key != Key.DirectionRight)) {
                        return@onPreviewKeyEvent false
                    }
                    if (event.type == KeyEventType.KeyDown && event.nativeKeyEvent.repeatCount == 0) {
                        val forward = (event.key == Key.DirectionRight) != rtl
                        onSkip(if (forward) 10.0 else -10.0)
                    }
                    true
                }
                .semantics {
                    contentDescription = "Playback position"
                    val time = if (duration > 0.0) "$elapsed of ${clock(duration)}" else elapsed
                    stateDescription = if (chapter == null) time else "$time, $chapter"
                    progressBarRangeInfo = ProgressBarRangeInfo(sliderValue, sliderRange)
                    if (seekable) {
                        setProgress { seconds ->
                            val target = seconds.coerceIn(sliderRange)
                            if (!target.isFinite() || target == sliderValue) {
                                false
                            } else {
                                onSeek(target.toDouble())
                                true
                            }
                        }
                    } else {
                        disabled()
                    }
                }
                .focusable(seekable, interactions)
                .pointerInput(seekable, rtl) {
                    if (!seekable) return@pointerInput
                    val inset = ThumbRadius.toPx()
                    val preciseTravel = 28.dp.toPx()
                    fun timeAt(x: Float): Double {
                        val width = (size.width - 2 * inset).coerceAtLeast(1f)
                        val fraction = ((x - inset) / width).coerceIn(0f, 1f)
                        return currentDuration * (if (rtl) 1f - fraction else fraction)
                    }
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        down.consume()
                        val start = currentPosition
                        val span = (size.width - 2 * inset).coerceAtLeast(1f)
                        val returnWindow = (currentDuration * 12.dp.toPx() / span).coerceIn(0.2, 1.0)
                        draft = timeAt(down.position.x)
                        var drifted = false
                        var cancel = false
                        var fineAnchor: Pair<Float, Double>? = null
                        try {
                            while (true) {
                                val changes = awaitPointerEvent().changes
                                val touch = changes.firstOrNull { it.id == down.id } ?: break
                                if (touch.isConsumed || changes.any { it.id != down.id && it.pressed }) break
                                if (fineAnchor == null && down.position.y - touch.position.y >= preciseTravel) {
                                    fineAnchor = touch.position.x to (draft ?: start)
                                }
                                val target = fineAnchor?.let { (x, at) ->
                                    val distance = (touch.position.x - x) / span
                                    val delta = minOf(60.0, currentDuration) * (if (rtl) -distance else distance)
                                    (at + delta).coerceIn(0.0, currentDuration)
                                } ?: timeAt(touch.position.x)
                                touch.consume()
                                if (abs(target - start) > 2 * returnWindow) drifted = true
                                val returning = drifted && abs(target - start) <= returnWindow
                                if (!touch.pressed) {
                                    if (!returning) commitSeek(target)
                                    break
                                }
                                if (returning && !cancel) haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                cancel = returning
                                draft = target
                                if (fineAnchor != null) previewSeek(SeekPreview(target, returning))
                            }
                        } finally {
                            draft = null
                            previewSeek(null)
                        }
                    }
                },
        )
    }
}

@Composable
private fun TimelineTrack(
    duration: Double,
    position: Double,
    bufferedRanges: List<PlaybackBufferRange>,
    chapters: List<ChapterCue>,
    rtl: Boolean,
    scrubbing: Boolean,
    focused: Boolean,
    enabled: Boolean,
    modifier: Modifier,
) {
    Canvas(modifier) {
        val inset = ThumbRadius.toPx()
        val length = size.width - 2 * inset
        if (length <= 0f) return@Canvas
        val thickness = (if (scrubbing) 6.dp else 4.dp).toPx()
        val top = center.y - thickness / 2
        val bottom = top + thickness
        fun along(seconds: Double) = length * (seconds / duration).coerceIn(0.0, 1.0).toFloat()
        fun x(seconds: Double) = inset + if (rtl) length - along(seconds) else along(seconds)
        fun segment(start: Double, end: Double, color: Color) {
            val left = x(if (rtl) end else start)
            val width = along(end) - along(start)
            if (width > 0f) drawRect(color, Offset(left, top), Size(width, thickness))
        }
        val rail = Path().apply {
            addRoundRect(RoundRect(Rect(inset, top, inset + length, bottom), CornerRadius(thickness / 2)))
        }
        clipPath(rail) {
            segment(0.0, duration, PlayerColors.rail)
            for (range in bufferedRanges) segment(range.start, range.end, PlayerColors.buffered)
            segment(0.0, position, PrimaryText)
        }
        val markerGap = 5.dp.toPx()
        var lastMark = 0f
        for (chapter in chapters) {
            val at = along(chapter.position)
            if (at - lastMark < markerGap || length - at < markerGap) continue
            lastMark = at
            val strokeX = x(chapter.position)
            val from = Offset(strokeX, top - 1.dp.toPx())
            val to = Offset(strokeX, bottom + 1.dp.toPx())
            drawLine(PlayerColors.chapterEdge, from, to, 3.dp.toPx(), StrokeCap.Round)
            drawLine(Secondary, from, to, 1.dp.toPx(), StrokeCap.Round)
        }
        val knob = Offset(x(position), center.y)
        val radius = if (scrubbing || focused) inset else 6.dp.toPx()
        val edge = 1.dp.toPx()
        drawCircle(if (enabled) PrimaryText else Muted, radius, knob)
        if (focused) drawCircle(PlayerColors.focus, radius, knob, style = Stroke(edge))
        if (scrubbing) drawCircle(Canvas, 2.5.dp.toPx(), knob)
    }
}
