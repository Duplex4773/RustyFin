package org.rustyfin.app

import android.app.Application
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.Uri
import android.provider.Settings
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.rustyfin.bridge.AndroidUpdate
import org.rustyfin.bridge.AndroidUpdateProgress
import org.rustyfin.bridge.BridgeException
import org.rustyfin.bridge.checkAndroidUpdate
import java.io.File
import java.io.IOException

internal data class UpdateDetails(val version: String, val bytes: ULong)
internal data class UpdateProgress(val bytes: ULong = 0uL, val total: ULong = 0uL)

internal interface AppUpdateOffer : AutoCloseable {
    val details: UpdateDetails
    fun withVerifiedApk(staging: File, progress: AndroidUpdateProgress, copy: (File) -> Unit)
}

private class GitHubUpdateOffer(private val update: AndroidUpdate) : AppUpdateOffer {
    override val details = UpdateDetails(update.version(), update.sizeBytes())

    override fun withVerifiedApk(staging: File, progress: AndroidUpdateProgress, copy: (File) -> Unit) {
        // The native guard deletes the file on close. Keep it through the installer copy and fsync.
        update.download(staging.path, progress).use { apk -> copy(File(apk.path())) }
    }

    override fun close() = update.close()
}

internal sealed interface AppUpdateState {
    data object Idle : AppUpdateState
    data object Checking : AppUpdateState
    data class Available(val update: UpdateDetails, val permissionNeeded: Boolean = false) : AppUpdateState
    data class Downloading(val update: UpdateDetails) : AppUpdateState
    data class Installing(val id: Int, val confirmation: Intent? = null, val opened: Boolean = false) : AppUpdateState
    data class Notice(val text: String, val error: Boolean = false) : AppUpdateState
}

internal class AppUpdateModel(
    private val app: Application,
    private val checkUpdate: (String) -> AppUpdateOffer?,
) : AndroidViewModel(app) {
    constructor(app: Application) : this(app, { version ->
        checkAndroidUpdate(version)?.let(::GitHubUpdateOffer)
    })

    private val installer = UpdateInstaller(app)
    private var offer: AppUpdateOffer? = null
    private val progressState = MutableStateFlow(UpdateProgress())
    val progress = progressState.asStateFlow()
    var state: AppUpdateState by mutableStateOf(AppUpdateState.Idle)
        private set
    val busy: Boolean
        get() = state is AppUpdateState.Checking || state is AppUpdateState.Downloading || state is AppUpdateState.Installing

    init {
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            UpdateInstallReceiver.results.collect(::installResult)
        }
    }

    fun check() {
        if (busy) return
        offer?.close()
        offer = null
        state = AppUpdateState.Checking
        viewModelScope.launch {
            var checked: AppUpdateOffer? = null
            try {
                val details = withContext(Dispatchers.IO) {
                    val update = checkUpdate(installer.installedVersion())
                    checked = update
                    update?.details
                }
                offer = checked
                state = if (details == null) AppUpdateState.Notice("You’re up to date.")
                else AppUpdateState.Available(details)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                state = AppUpdateState.Notice("Could not check GitHub Releases for Android updates.", error = true)
            } finally {
                if (checked !== offer) checked?.close()
            }
        }
    }

    fun permissionChanged() {
        val available = state as? AppUpdateState.Available ?: return
        if (available.permissionNeeded && installer.canInstall()) {
            state = available.copy(permissionNeeded = false)
        }
    }

    fun openInstallSettings(launch: (Intent) -> Unit) {
        try {
            launch(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.fromParts("package", app.packageName, null)))
        } catch (error: RuntimeException) {
            state = AppUpdateState.Notice("Could not open Android install settings.", error = true)
        }
    }

    fun downloadAndInstall() {
        val available = state as? AppUpdateState.Available ?: return
        val update = offer ?: return
        if (!installer.canInstall()) {
            state = available.copy(permissionNeeded = true)
            return
        }
        offer = null
        progressState.value = UpdateProgress(total = available.update.bytes)
        state = AppUpdateState.Downloading(available.update)
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            var sessionId: Int? = null
            var committed = false
            try {
                withContext(Dispatchers.IO) {
                    val staging = File(app.cacheDir, "app-updates")
                    if (!staging.mkdirs() && !staging.isDirectory) throw IOException("Could not create update staging.")
                    staging.listFiles()?.forEach { file ->
                        if (file.name.startsWith("RustyFin-update-") && file.name.endsWith("-android.apk")) file.delete()
                    }
                    update.withVerifiedApk(staging, object : AndroidUpdateProgress {
                        override fun transferred(bytes: ULong, expected: ULong) {
                            progressState.value = UpdateProgress(bytes, expected)
                        }
                    }) { apk ->
                        ensureActive()
                        sessionId = installer.stage(apk, available.update.version)
                    }
                }
                val id = checkNotNull(sessionId)
                state = AppUpdateState.Installing(id)
                withContext(Dispatchers.IO) {
                    installer.commit(id)
                    committed = true
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: UpdateRejected) {
                state = AppUpdateState.Notice(error.message.orEmpty(), error = true)
            } catch (error: BridgeException) {
                state = AppUpdateState.Notice("Could not download and verify the RustyFin update.", error = true)
            } catch (error: Exception) {
                state = AppUpdateState.Notice("Could not prepare the Android installer.", error = true)
            } finally {
                update.close()
                if (!committed) {
                    sessionId?.let { id -> withContext(NonCancellable + Dispatchers.IO) { installer.abandon(id) } }
                }
            }
        }
    }

    fun openInstaller(launch: (Intent) -> Unit) {
        val current = state as? AppUpdateState.Installing ?: return
        val confirmation = current.confirmation ?: return
        try {
            launch(confirmation)
            state = current.copy(confirmation = null, opened = true)
        } catch (error: RuntimeException) {
            cancelInstallation("Could not open the Android installer.", error = true)
        }
    }

    fun cancelInstallation() = cancelInstallation("Installation cancelled.")

    private fun cancelInstallation(message: String, error: Boolean = false) {
        val current = state as? AppUpdateState.Installing ?: return
        state = current.copy(confirmation = null, opened = false)
        viewModelScope.launch {
            withContext(Dispatchers.IO) { installer.abandon(current.id) }
            if ((state as? AppUpdateState.Installing)?.id == current.id) {
                state = AppUpdateState.Notice(message, error)
            }
        }
    }

    private fun installResult(result: UpdateInstallResult) {
        val current = state as? AppUpdateState.Installing ?: return
        if (current.id != result.id) return
        state = when (result.status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                if (result.confirmation != null) current.copy(confirmation = result.confirmation, opened = false)
                else {
                    cancelInstallation("Android did not supply an installer confirmation.", error = true)
                    return
                }
            }
            PackageInstaller.STATUS_SUCCESS -> AppUpdateState.Notice("RustyFin updated.")
            PackageInstaller.STATUS_FAILURE_ABORTED -> AppUpdateState.Notice("Installation cancelled.")
            else -> AppUpdateState.Notice("Android could not install the update.", error = true)
        }
    }

    override fun onCleared() {
        offer?.close()
    }
}
