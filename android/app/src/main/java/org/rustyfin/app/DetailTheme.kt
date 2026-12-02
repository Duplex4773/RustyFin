package org.rustyfin.app

import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.viewinterop.AndroidView
import org.rustyfin.bridge.TitleKey

@Composable
internal fun DetailTheme(model: PhoneModel, title: TitleKey) {
    if (model.cast.routeSelected) return
    LaunchedEffect(model, title) { model.showDetailTheme(title) }
    model.detailBackdropGeneration?.let { generation ->
        key(generation) {
            AndroidView(
                factory = { context ->
                    SurfaceView(context).apply {
                        holder.addCallback(object : SurfaceHolder.Callback {
                            private var token = 0L

                            override fun surfaceCreated(holder: SurfaceHolder) = Unit

                            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
                                if (!holder.surface.isValid || width <= 0 || height <= 0) return
                                if (token == 0L) token = NativeSurface.retain(holder.surface)
                                if (token != 0L) model.attachDetailBackdrop(generation, Output(token, width, height))
                            }

                            override fun surfaceDestroyed(holder: SurfaceHolder) {
                                if (token == 0L) return
                                model.detachDetailBackdrop(generation, token)
                                NativeSurface.release(token)
                                token = 0
                            }
                        })
                    }
                },
                modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f).background(Panel)
                    .semantics { contentDescription = "Details theme backdrop" },
            )
        }
    }
}
