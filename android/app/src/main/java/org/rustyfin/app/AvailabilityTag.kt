package org.rustyfin.app

import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
internal fun AvailabilityTag(available: Boolean, modifier: Modifier = Modifier) {
    Surface(modifier, shape = RoundedCornerShape(4.dp), color = Panel.copy(alpha = 0.94f)) {
        Text(if (available) "Available offline" else "Unavailable offline",
            Modifier.padding(horizontal = 7.dp, vertical = 3.dp),
            style = MaterialTheme.typography.labelSmall, color = if (available) Available else Secondary)
    }
}
