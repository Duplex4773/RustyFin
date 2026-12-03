package org.rustyfin.app

import android.os.SystemClock
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.abs

private enum class Motion { TAP, SWIPE, HOLD, SCRUB, MULTITOUCH, IGNORE }

private data class PictureTap(val side: Int, val fingers: Int, val time: Long)

@Composable
internal fun Modifier.playbackGestures(
    fullscreen: Boolean,
    onTap: () -> Unit,
    onSkip: ((Int) -> Unit)?,
    onChapter: ((Int) -> Unit)?,
    onHoldSpeed: ((Boolean) -> Unit)?,
    onScrub: ((Float) -> Unit)?,
    onScrubEnd: (Boolean) -> Unit,
    onZoom: ((Float) -> Unit)?,
    onToggleFullscreen: () -> Unit,
): Modifier {
    val latestTap by rememberUpdatedState(onTap)
    val latestSkip by rememberUpdatedState(onSkip)
    val latestChapter by rememberUpdatedState(onChapter)
    val latestHoldSpeed by rememberUpdatedState(onHoldSpeed)
    val latestScrub by rememberUpdatedState(onScrub)
    val latestScrubEnd by rememberUpdatedState(onScrubEnd)
    val latestZoom by rememberUpdatedState(onZoom)
    val latestToggleFullscreen by rememberUpdatedState(onToggleFullscreen)
    return pointerInput(fullscreen) {
        val slop = viewConfiguration.touchSlop
        val tapTimeout = viewConfiguration.doubleTapTimeoutMillis
        val holdTimeout = viewConfiguration.longPressTimeoutMillis
        val fullscreenTravel = 72.dp.toPx()
        coroutineScope {
            var pendingTap: PictureTap? = null
            var singleTap: Job? = null
            var skipChain: PictureTap? = null

            fun tap(position: Offset, width: Int, fingers: Int, time: Long) {
                val side = when {
                    position.x < width * 0.4f -> -1
                    position.x > width * 0.6f -> 1
                    else -> 0
                }
                val current = PictureTap(side, fingers, time)
                val chain = skipChain
                if (fingers == 1 && side != 0 && chain?.side == side && time - chain.time <= 650) {
                    latestSkip?.invoke(side * 10)
                    skipChain = current
                    return
                }
                skipChain = null
                val previous = pendingTap
                singleTap?.cancel()
                if (previous != null && previous.fingers == fingers && previous.side == side &&
                    time - previous.time <= tapTimeout
                ) {
                    pendingTap = null
                    if (fingers == 2) {
                        if (side != 0) latestChapter?.invoke(side)
                    } else if (side != 0 && latestSkip != null) {
                        latestSkip?.invoke(side * 10)
                        skipChain = current
                    } else latestTap()
                } else {
                    pendingTap = current
                    singleTap = launch {
                        delay(tapTimeout)
                        pendingTap = null
                        if (fingers == 1) latestTap()
                    }
                }
            }

            awaitEachGesture {
                val down = awaitFirstDown()
                down.consume()
                var motion = Motion.TAP
                var last = down.position
                var twoFingerTap = false
                var multiCenter = Offset.Zero
                var multiSpan = 0f
                var lastSpan = 0f
                var pinching = false
                var pinchScale = 1f
                // Capture the callback so cancellation restores the rate even if the UI recomposes.
                val holdSpeed = latestHoldSpeed
                try {
                    while (true) {
                        val event = if (motion == Motion.TAP && (holdSpeed != null || latestScrub != null)) {
                            val remaining = down.uptimeMillis + holdTimeout - SystemClock.uptimeMillis()
                            withTimeoutOrNull(remaining.coerceAtLeast(1)) { awaitPointerEvent() }
                        } else awaitPointerEvent()
                        if (event == null) {
                            motion = Motion.HOLD
                            holdSpeed?.invoke(true)
                            continue
                        }
                        if (event.changes.any { it.isConsumed }) break
                        val pressed = event.changes.filter { it.pressed }
                        event.changes.forEach { it.consume() }
                        if (pressed.isEmpty()) {
                            val time = event.changes.first().uptimeMillis
                            when (motion) {
                                Motion.TAP -> tap(last, size.width, 1, time)
                                Motion.SWIPE -> {
                                    val travel = last - down.position
                                    val vertical = if (fullscreen) travel.y else -travel.y
                                    if (vertical >= fullscreenTravel && vertical > abs(travel.x)) {
                                        latestToggleFullscreen()
                                    }
                                }
                                Motion.SCRUB -> {
                                    latestScrubEnd(true)
                                    motion = Motion.IGNORE
                                }
                                Motion.MULTITOUCH -> {
                                    if (twoFingerTap && time - down.uptimeMillis < holdTimeout) {
                                        tap(multiCenter, size.width, 2, time)
                                    } else if (!fullscreen && pinchScale >= 1.2f) {
                                        latestToggleFullscreen()
                                    }
                                }
                                else -> Unit
                            }
                            break
                        }
                        if (pressed.size > 2) {
                            if (motion == Motion.HOLD) holdSpeed?.invoke(false)
                            if (motion == Motion.SCRUB) latestScrubEnd(false)
                            motion = Motion.IGNORE
                        }
                        if (motion == Motion.IGNORE) continue

                        if (pressed.size == 2) {
                            val a = pressed[0].position
                            val b = pressed[1].position
                            val center = (a + b) / 2f
                            val span = (a - b).getDistance()
                            if (motion != Motion.MULTITOUCH) {
                                if (motion == Motion.HOLD) holdSpeed?.invoke(false)
                                if (motion == Motion.SCRUB) latestScrubEnd(false)
                                twoFingerTap = motion == Motion.TAP
                                motion = Motion.MULTITOUCH
                                multiCenter = center
                                multiSpan = span
                                lastSpan = span
                            } else if (lastSpan == 0f) {
                                multiSpan = span
                                lastSpan = span
                            } else if (span > 0f) {
                                if ((center - multiCenter).getDistance() > slop) twoFingerTap = false
                                if (abs(span - multiSpan) > slop) {
                                    pinching = true
                                    twoFingerTap = false
                                }
                                if (pinching) {
                                    val scale = span / lastSpan
                                    pinchScale *= scale
                                    latestZoom?.invoke(scale)
                                    lastSpan = span
                                }
                            }
                        } else if (motion == Motion.MULTITOUCH) {
                            lastSpan = 0f
                        } else {
                            last = pressed.single().position
                            val delta = last - down.position
                            if (motion == Motion.TAP && delta.getDistance() > slop) {
                                motion = Motion.SWIPE
                            }
                            if (motion == Motion.HOLD && abs(delta.x) > slop && abs(delta.x) > abs(delta.y) &&
                                latestScrub != null
                            ) {
                                holdSpeed?.invoke(false)
                                motion = Motion.SCRUB
                            }
                            if (motion == Motion.SCRUB) latestScrub?.invoke(delta.x / size.width.coerceAtLeast(1))
                        }
                    }
                } finally {
                    if (motion == Motion.HOLD) holdSpeed?.invoke(false)
                    if (motion == Motion.SCRUB) latestScrubEnd(false)
                }
            }
        }
    }
}
