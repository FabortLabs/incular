package dev.incular.secrets

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.security.KeyStore
import java.security.UnrecoverableKeyException
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The Android half of `incular-secrets`; its Rust half makes one call at a time.
 *
 * Each secret is a file: the IV of AES-GCM, then the encrypted value. The files stay out of
 * backups, because the key never leaves this device.
 */
@Suppress("unused")
object Secrets {
    private const val KEYSTORE = "AndroidKeyStore"
    private const val KEY = "dev.incular.secrets"
    private const val CIPHER = "AES/GCM/NoPadding"
    private const val IV_BYTES = 12
    private const val TAG_BITS = 128

    /** Null too for a value whose key is gone. */
    @JvmStatic
    fun get(context: Context, directory: String, name: String): ByteArray? {
        val saved = try {
            file(context, directory, name).readFully()
        } catch (_: FileNotFoundException) {
            return null
        }
        if (saved.size < IV_BYTES) return null
        val key = existingKey() ?: return null
        return try {
            Cipher.getInstance(CIPHER).run {
                init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(TAG_BITS, saved, 0, IV_BYTES))
                doFinal(saved, IV_BYTES, saved.size - IV_BYTES)
            }
        } catch (_: AEADBadTagException) {
            null
        }
    }

    @JvmStatic
    fun set(context: Context, directory: String, name: String, value: ByteArray) {
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, existingKey() ?: newKey())
        val encrypted = cipher.doFinal(value)
        val file = file(context, directory, name)
        val parent = file.baseFile.parentFile!!
        if (!parent.isDirectory && !parent.mkdirs()) throw IOException("cannot create $parent")
        val output = file.startWrite()
        try {
            output.write(cipher.iv)
            output.write(encrypted)
        } catch (error: IOException) {
            file.failWrite(output)
            throw error
        }
        file.finishWrite(output)
    }

    @JvmStatic
    fun remove(context: Context, directory: String, name: String) =
        file(context, directory, name).delete()

    @JvmStatic
    fun clear(context: Context, directory: String) {
        val files = directory(context, directory)
        if (files.exists() && !files.deleteRecursively()) throw IOException("cannot delete $files")
    }

    private fun directory(context: Context, directory: String) =
        File(File(context.noBackupFilesDir, "incular-secrets"), directory)

    /** Named in hexadecimal digits, because a name may hold any character. */
    private fun file(context: Context, directory: String, name: String): AtomicFile {
        val digits = name.toByteArray().joinToString("") { "%02x".format(it) }
        return AtomicFile(File(directory(context, directory), digits))
    }

    private fun existingKey(): SecretKey? = try {
        KeyStore.getInstance(KEYSTORE).apply { load(null) }.getKey(KEY, null) as SecretKey?
    } catch (_: UnrecoverableKeyException) {
        // Some systems lose keys in an update. A new one takes its place.
        null
    }

    private fun newKey(): SecretKey =
        KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).run {
            init(
                KeyGenParameterSpec.Builder(
                    KEY,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
            generateKey()
        }
}
