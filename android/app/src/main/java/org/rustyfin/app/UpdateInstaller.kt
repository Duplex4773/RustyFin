package org.rustyfin.app

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.os.Build
import androidx.core.content.IntentCompat
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import java.io.File
import java.io.IOException

internal const val UPDATE_PACKAGE_ID = "org.rustyfin.app"
private const val INSTALL_RESULT = "org.rustyfin.app.UPDATE_INSTALL_RESULT"
private const val CALLBACK_SESSION = "org.rustyfin.app.UPDATE_CALLBACK_SESSION"

internal class UpdateRejected(message: String) : IOException(message)

internal class UpdateInstaller(private val context: Context) {
    private val packages = context.packageManager
    private val installer get() = packages.packageInstaller

    fun canInstall(): Boolean = context.packageName == UPDATE_PACKAGE_ID && packages.canRequestPackageInstalls()

    fun installedVersion(): String = installed().versionName
        ?: throw UpdateRejected("The installed RustyFin version is unavailable.")

    fun stage(apk: File, version: String): Int {
        val current = installed()
        val candidate = packages.getPackageArchiveInfo(apk.path, signingFlags)
            ?: throw UpdateRejected("Android could not read the update APK.")
        if (candidate.packageName != UPDATE_PACKAGE_ID) {
            throw UpdateRejected("The update APK has a different application ID.")
        }
        if (candidate.versionName != version) {
            throw UpdateRejected("The APK version does not match the GitHub release.")
        }
        val currentSigners = current.currentSigners()
        if (currentSigners.isEmpty() || currentSigners != candidate.currentSigners()) {
            throw UpdateRejected("The update signer does not match the installed RustyFin app.")
        }
        if (candidate.updateVersionCode() <= current.updateVersionCode()) {
            throw UpdateRejected("The APK version code must be higher than the installed app's.")
        }
        if (!canInstall()) throw UpdateRejected("Allow RustyFin to install apps in Android Settings.")

        // A process killed during an earlier attempt can leave a session owned by this updater.
        // Only this app's own sessions for this package are eligible for cleanup.
        for (session in installer.mySessions) {
            if (session.appPackageName == UPDATE_PACKAGE_ID) abandon(session.sessionId)
        }
        val size = apk.length()
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(UPDATE_PACKAGE_ID)
            setSize(size)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
            }
        }
        val id = installer.createSession(params)
        try {
            installer.openSession(id).use { session ->
                apk.inputStream().use { input ->
                    session.openWrite("base.apk", 0, size).use { output ->
                        if (input.copyTo(output) != size) throw IOException("Could not copy the complete update.")
                        session.fsync(output)
                    }
                }
            }
            return id
        } catch (error: Exception) {
            abandon(id)
            throw error
        }
    }

    fun commit(id: Int) {
        val callback = installCallback(context, id, PendingIntent.FLAG_UPDATE_CURRENT)
            ?: throw IOException("Could not register the Android installer result.")
        try {
            installer.openSession(id).use { session -> session.commit(callback.intentSender) }
        } catch (error: Exception) {
            callback.cancel()
            throw error
        }
    }

    fun abandon(id: Int) {
        installCallback(context, id, PendingIntent.FLAG_NO_CREATE)?.cancel()
        runCatching { installer.abandonSession(id) }
    }

    private fun installed(): PackageInfo {
        if (context.packageName != UPDATE_PACKAGE_ID) {
            throw UpdateRejected("Updates are available for the standard RustyFin app.")
        }
        return packages.getPackageInfo(UPDATE_PACKAGE_ID, signingFlags)
    }

    @Suppress("DEPRECATION")
    private val signingFlags: Int
        get() = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) PackageManager.GET_SIGNING_CERTIFICATES
        else PackageManager.GET_SIGNATURES

    @Suppress("DEPRECATION")
    private fun PackageInfo.currentSigners(): Set<Signature> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) signingInfo?.apkContentsSigners.orEmpty().toSet()
        else signatures.orEmpty().toSet()

    @Suppress("DEPRECATION")
    private fun PackageInfo.updateVersionCode(): Long =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) longVersionCode else versionCode.toLong()
}

private fun installCallback(context: Context, id: Int, flags: Int): PendingIntent? {
    val intent = Intent(context, UpdateInstallReceiver::class.java).apply {
        action = INSTALL_RESULT
        putExtra(CALLBACK_SESSION, id)
    }
    // Android fills in its status, including the installer confirmation Intent.
    val mutability = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
    return PendingIntent.getBroadcast(context, id, intent, flags or mutability)
}

internal data class UpdateInstallResult(val id: Int, val status: Int, val confirmation: Intent?)

class UpdateInstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != INSTALL_RESULT) return
        val id = intent.getIntExtra(CALLBACK_SESSION, -1)
        if (id == -1 || intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != id) return
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        val confirmation = if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
        } else {
            installCallback(context, id, PendingIntent.FLAG_NO_CREATE)?.cancel()
            null
        }
        pendingResults.tryEmit(UpdateInstallResult(id, status, confirmation))
    }

    companion object {
        private val pendingResults = MutableSharedFlow<UpdateInstallResult>(extraBufferCapacity = 8)
        internal val results = pendingResults.asSharedFlow()
    }
}
