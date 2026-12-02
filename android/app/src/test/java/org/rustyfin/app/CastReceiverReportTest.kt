package org.rustyfin.app

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CastReceiverReportTest {
    @Test fun readsJellyfinReceiverPlaybackStateInSeconds() {
        val report = CastReceiverReport.read(JSONObject("""
            {"ItemId":"episode","NowPlayingItem":{"Id":"episode","RunTimeTicks":1200000000},
             "PlayState":{"MediaSourceId":"directors-cut","PlaySessionId":"active-session",
                          "PositionTicks":425000000,"IsPaused":true,"CanSeek":true}}
        """.trimIndent()))!!
        assertEquals(42.5, report.position!!, 0.001)
        assertEquals(120.0, report.duration!!, 0.001)
        assertEquals(true, report.paused)
        assertEquals(true, report.seekable)
        assertTrue(report.matches("episode", "directors-cut", "active-session"))
        assertFalse(report.matches("episode", "main-edition", "active-session"))
        assertFalse(report.matches("episode", "directors-cut", "previous-session"))
        assertFalse(report.matches("other-episode", "directors-cut", "active-session"))
    }

    @Test fun missingPlaybackFieldsStayUnknown() {
        val report = CastReceiverReport.read(JSONObject("""
            {"ItemId":"episode","PlayState":{"MediaSourceId":null,"PlaySessionId":null,"PositionTicks":-1}}
        """.trimIndent()))!!
        assertNull(report.edition)
        assertNull(report.playbackId)
        assertNull(report.position)
        assertNull(report.duration)
        assertNull(report.paused)
        assertNull(report.seekable)
        assertNull(CastReceiverReport.read(JSONObject("""{"ItemId":"episode"}""")))
    }
}
