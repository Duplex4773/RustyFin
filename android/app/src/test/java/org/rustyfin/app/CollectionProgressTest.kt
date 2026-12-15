package org.rustyfin.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CollectionProgressTest {
    @Test fun remainingTimeRespectsWatchedFilmsAndResumePoints() {
        val films = listOf(FilmProgress(true, 0.0, null), FilmProgress(false, 42.0, 104.0), FilmProgress(false, 0.0, 116.0))
        assertEquals(178.0, requireNotNull(remainingTime(films)), 0.001)
        assertEquals(1f, films.first().fraction, 0f)
        assertEquals(42f / 104f, films[1].fraction, 0.001f)
    }

    @Test fun missingRuntimeAndEmptyLineupsDoNotClaimRemainingTime() {
        assertNull(remainingTime(emptyList()))
        assertNull(remainingTime(listOf(FilmProgress(false, 0.0, null))))
        assertNull(remainingTime(listOf(FilmProgress(true, 0.0, 10.0))))
        assertEquals(1f, FilmProgress(false, 50.0, 44.0).fraction, 0f)
    }
}
