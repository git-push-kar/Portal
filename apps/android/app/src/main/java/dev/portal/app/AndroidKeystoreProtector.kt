package dev.portal.app

import android.content.Context
import android.content.pm.PackageManager
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import uniffi.portal_uniffi.FfiException
import uniffi.portal_uniffi.FfiSecretProtector

/**
 * Wraps Portal's device secrets with an AES-256-GCM key that lives in the
 * Android Keystore and is never exported to the app process.
 *
 * Blob layout: `version (1) || iv (12) || ciphertext || tag (16)`.
 * The Rust core passes a `purpose` label that is bound as GCM associated
 * data, so a blob wrapped for one purpose cannot be unwrapped as another.
 */
class AndroidKeystoreProtector(context: Context) : FfiSecretProtector {
    private val strongBoxAvailable =
        context.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)

    override fun protect(purpose: ByteArray, plaintext: ByteArray): ByteArray = guard {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(purpose)
        val iv = cipher.iv
        check(iv.size == IV_LEN) { "unexpected IV length ${iv.size}" }
        val sealed = cipher.doFinal(plaintext)
        byteArrayOf(BLOB_VERSION) + iv + sealed
    }

    override fun unprotect(purpose: ByteArray, blob: ByteArray): ByteArray = guard {
        require(blob.size > 1 + IV_LEN + TAG_LEN) { "protected blob is too short" }
        require(blob[0] == BLOB_VERSION) { "unsupported blob version ${blob[0]}" }
        val iv = blob.copyOfRange(1, 1 + IV_LEN)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_LEN * 8, iv))
        cipher.updateAAD(purpose)
        cipher.doFinal(blob, 1 + IV_LEN, blob.size - 1 - IV_LEN)
    }

    @Synchronized
    private fun key(): SecretKey {
        val keyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        (keyStore.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        return if (strongBoxAvailable) {
            try {
                generate(strongBox = true)
            } catch (_: StrongBoxUnavailableException) {
                generate(strongBox = false)
            }
        } else {
            generate(strongBox = false)
        }
    }

    private fun generate(strongBox: Boolean): SecretKey {
        val spec = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setRandomizedEncryptionRequired(true)
            .setIsStrongBoxBacked(strongBox)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
            .apply { init(spec) }
            .generateKey()
    }

    /** Reports failures to Rust as a typed error without leaking key material. */
    private inline fun guard(block: () -> ByteArray): ByteArray =
        try {
            block()
        } catch (error: FfiException) {
            throw error
        } catch (error: Exception) {
            throw FfiException.Keystore(detail = "${error.javaClass.simpleName}: ${error.message}")
        }

    private companion object {
        const val ANDROID_KEYSTORE = "AndroidKeyStore"
        const val KEY_ALIAS = "dev.portal.device-wrap.v1"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val BLOB_VERSION: Byte = 1
        const val IV_LEN = 12
        const val TAG_LEN = 16
    }
}
