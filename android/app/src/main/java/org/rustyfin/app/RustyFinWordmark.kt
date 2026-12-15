package org.rustyfin.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun RustyFinWordmark(modifier: Modifier = Modifier) {
    val assets = LocalContext.current.assets
    val brand by produceState<Bitmap?>(null, assets) {
        value = withContext(Dispatchers.IO) {
            runCatching { assets.open("waterline.png").use(BitmapFactory::decodeStream) }.getOrNull()
        }
    }
    val image = brand
    if (image != null) {
        Image(image.asImageBitmap(), "RustyFin", modifier, contentScale = ContentScale.Fit)
    } else {
        Text("RustyFin", modifier, color = Color.White, style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold)
    }
}
