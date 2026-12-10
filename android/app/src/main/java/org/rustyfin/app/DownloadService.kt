package org.rustyfin.app

import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.rustyfin.bridge.BridgeException
import org.rustyfin.bridge.Client
import org.rustyfin.bridge.DownloadTransfer

class RustyFinApplication : Application() {
    internal val credentials by lazy { Credentials(this) }
    @OptIn(ExperimentalCoroutinesApi::class)
    internal val downloadMaintenance = Dispatchers.IO.limitedParallelism(1)
    internal val downloadWork = DownloadWork()
    private val restoreLock = Mutex()
    private var restored = false
    private val client by lazy {
        val name = Build.MODEL.filter { it.code in 32..126 && it != '"' && it != '\\' }
        Client("Android ${name.trim()}".trim(), credentials.installationId(), BuildConfig.VERSION_NAME,
            noBackupFilesDir.resolve("jellyfin").path, cacheDir.path, credentials)
    }

    internal suspend fun openClient(): Client = withContext(Dispatchers.IO) {
        restoreLock.withLock {
            if (!restored) {
                client.restore()
                restored = true
            }
            client
        }
    }
}

internal class DownloadWork {
    val drainLock = Mutex()
    private val progress = MutableStateFlow<TransferActivity?>(null)
    private val change = MutableStateFlow(0L)
    val activity = progress.asStateFlow()
    val changes = change.asStateFlow()
    var running = false
    var active: DownloadTransfer? = null

    fun update(activity: TransferActivity) {
        progress.value = activity
    }

    fun finished() {
        active = null
        progress.value = null
        change.value += 1
    }
}

class DownloadService : Service() {
    private val app by lazy { application as RustyFinApplication }
    private val work get() = app.downloadWork
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val notifications by lazy { getSystemService(NotificationManager::class.java) }
    private var worker: Job? = null
    private var startRequest = 0

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        startRequest = startId
        notifications.createNotificationChannel(NotificationChannel(CHANNEL, "Downloads", NotificationManager.IMPORTANCE_LOW))
        ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(null), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        if (worker?.isActive != true) {
            worker = scope.launch {
                work.drainLock.withLock {
                    work.running = true
                    try {
                        drain(app.openClient())
                    } catch (_: BridgeException) {
                        // The account and queued records remain in private storage for the next attempt.
                    } finally {
                        work.running = false
                        stopSelf(startRequest)
                    }
                }
            }
        }
        return START_STICKY
    }

    private suspend fun drain(client: Client) {
        val failed = mutableSetOf<String>()
        while (scope.isActive) {
            val request = startRequest
            val accounts = withContext(Dispatchers.IO) { client.profiles() }
            var processed = false
            for (account in accounts) {
                if (account.key in failed) continue
                try {
                    val transfer = withContext(Dispatchers.IO) { client.nextDownload(account.key) } ?: continue
                    processed = true
                    transfer.use {
                        if (runTransfer(it)) {
                            withContext(app.downloadMaintenance) { client.downloadFinished(account.key) }
                        }
                    }
                } catch (_: BridgeException) {
                    failed.add(account.key)
                }
            }
            if (request != startRequest) failed.clear()
            else if (!processed) return
        }
    }

    private suspend fun runTransfer(transfer: DownloadTransfer): Boolean = coroutineScope {
        val key = transfer.key()
        work.active = transfer
        val lock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "RustyFin:Download")
        lock.acquire(6 * 60 * 60 * 1000L)
        val monitor = launch {
            var previous: Long? = null
            var lastSample = SystemClock.elapsedRealtime()
            var lastPercent: Int? = null
            while (isActive) {
                val progress = withContext(Dispatchers.IO) {
                    transfer.pauseIfRequested()
                    transfer.progress()
                }
                val now = SystemClock.elapsedRealtime()
                val received = progress.received.coerceAtMost(Long.MAX_VALUE.toULong()).toLong()
                val total = progress.total?.coerceAtMost(Long.MAX_VALUE.toULong())?.toLong()
                val elapsed = (now - lastSample).coerceAtLeast(1)
                val speed = previous?.let { ((received - it).coerceAtLeast(0) * 1000.0 / elapsed).toLong() }
                work.update(TransferActivity(key, received, total, speed))
                val percent = total?.let { (received.toDouble() / it * 100).toInt().coerceIn(0, 100) }
                if (percent != lastPercent) {
                    notifications.notify(NOTIFICATION_ID, notification(percent))
                    lastPercent = percent
                }
                previous = received
                lastSample = now
                delay(400)
            }
        }
        try {
            withContext(Dispatchers.IO) { transfer.run() }
        } finally {
            withContext(NonCancellable) {
                monitor.cancelAndJoin()
                if (lock.isHeld) lock.release()
                work.finished()
            }
        }
    }

    private fun notification(percent: Int?): Notification {
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_download)
            .setContentTitle("RustyFin downloads")
            .setContentText("Saving for offline playback")
            .setContentIntent(open)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setProgress(100, percent ?: 0, percent == null)
            .build()
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        work.active?.pauseTransfer()
        stopSelf()
    }

    override fun onDestroy() {
        work.active?.pauseTransfer()
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        private const val CHANNEL = "offline_downloads"
        private const val NOTIFICATION_ID = 37

        internal fun start(context: Context) {
            try {
                ContextCompat.startForegroundService(context, Intent(context, DownloadService::class.java))
            } catch (_: IllegalStateException) {
                // Android can refuse a start if the activity has just moved to the background.
            }
        }
    }
}
