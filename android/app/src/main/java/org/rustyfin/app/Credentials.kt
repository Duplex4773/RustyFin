package org.rustyfin.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import org.rustyfin.bridge.AndroidVault
import org.rustyfin.bridge.BridgeException
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

internal class Credentials(context: Context) : AndroidVault {
    private val storage = AtomicFile(File(context.noBackupFilesDir, "jellyfin-account"))
    private val profiles = File(context.noBackupFilesDir, "jellyfin-profiles")
    private val services = File(context.noBackupFilesDir, "service-credentials")
    private val installation = AtomicFile(File(context.noBackupFilesDir, "installation-id"))

    @Synchronized
    fun installationId(): String {
        if (installation.baseFile.exists()) return installation.readFully().decodeToString()
        return UUID.randomUUID().toString().also { installation.store(it.encodeToByteArray()) }
    }

    @Synchronized
    override fun read(): ByteArray? = vaultOperation { storage.decrypt() }

    @Synchronized
    override fun readProfiles(): List<ByteArray> = vaultOperation {
        profiles.listFiles().orEmpty()
            .filter { it.name.matches(profileKey) }
            .mapNotNull { AtomicFile(it).decrypt() }
    }

    private fun AtomicFile.decrypt(): ByteArray? {
        if (!baseFile.exists()) return null
        val record = readFully()
        check(record.size > 29 && record[0] == 1.toByte())
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, record.copyOfRange(1, 13)))
        return cipher.doFinal(record, 13, record.size - 13)
    }

    @Synchronized
    override fun write(bytes: ByteArray) = vaultOperation { storage.encrypt(bytes) }

    @Synchronized
    override fun writeProfile(key: String, bytes: ByteArray) = vaultOperation {
        check(key.matches(profileKey))
        check(profiles.isDirectory || profiles.mkdir())
        AtomicFile(File(profiles, key)).encrypt(bytes)
    }

    private fun AtomicFile.encrypt(bytes: ByteArray) {
        try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key())
            check(cipher.iv.size == 12)
            store(byteArrayOf(1) + cipher.iv + cipher.doFinal(bytes))
        } finally {
            bytes.fill(0)
        }
    }

    @Synchronized
    override fun delete() = vaultOperation {
        storage.delete()
        profiles.listFiles().orEmpty().filter { it.name.matches(profileKey) }
            .forEach { AtomicFile(it).delete() }
        services.listFiles().orEmpty().filter { it.name.matches(serviceFileKey) }
            .forEach { AtomicFile(it).delete() }
    }

    @Synchronized
    fun serviceAddress(profile: String, kind: String): String? = vaultOperation {
        val bytes = serviceFile(profile, kind).decrypt() ?: return@vaultOperation null
        try {
            JSONObject(bytes.decodeToString()).getString("address")
        } finally {
            bytes.fill(0)
        }
    }

    @Synchronized
    fun saveService(profile: String, kind: String, address: String, secret: String) = vaultOperation {
        check(services.isDirectory || services.mkdir())
        serviceFile(profile, kind).encrypt(
            JSONObject().put("address", address).put("secret", secret).toString().encodeToByteArray(),
        )
    }

    @Synchronized
    fun deleteService(profile: String, kind: String) = vaultOperation {
        serviceFile(profile, kind).delete()
    }

    private fun serviceFile(profile: String, kind: String): AtomicFile {
        check(profile.matches(profileKey) && kind.matches(Regex("[A-Z_]+")))
        return AtomicFile(File(services, "$profile-$kind"))
    }

    private fun key(): SecretKey {
        val keys = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keys.getKey(KEY, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder(KEY, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .build()
            )
            generateKey()
        }
    }

    private fun <T> vaultOperation(block: () -> T): T = try {
        block()
    } catch (_: Exception) {
        throw BridgeException.Failed("Android Keystore could not access the saved account.")
    }

    private fun AtomicFile.store(bytes: ByteArray) {
        val stream = startWrite()
        try {
            stream.write(bytes)
            finishWrite(stream)
        } catch (e: Exception) {
            failWrite(stream)
            throw e
        }
    }

    private companion object {
        const val KEY = "org.rustyfin.app.jellyfin.v1"
        val profileKey = Regex("[a-f0-9]{64}")
        val serviceFileKey = Regex("[a-f0-9]{64}-[A-Z_]+")
    }
}
