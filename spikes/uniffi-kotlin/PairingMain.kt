import java.io.File
import java.nio.file.Files
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import uniffi.portal_uniffi.FfiException
import uniffi.portal_uniffi.FfiLanHint
import uniffi.portal_uniffi.FfiPairingPhase
import uniffi.portal_uniffi.FfiSecretProtector
import uniffi.portal_uniffi.PortalDevice

/**
 * JVM stand-in for AndroidKeystoreProtector: same blob layout and AAD use,
 * but with an in-memory AES key instead of the Android Keystore.
 */
class JvmGcmProtector : FfiSecretProtector {
    private val key: SecretKey = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
    var calls = 0

    override fun protect(purpose: ByteArray, plaintext: ByteArray): ByteArray {
        calls++
        val iv = ByteArray(12).also(SecureRandom()::nextBytes)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key, GCMParameterSpec(128, iv))
        cipher.updateAAD(purpose)
        return byteArrayOf(1) + iv + cipher.doFinal(plaintext)
    }

    override fun unprotect(purpose: ByteArray, blob: ByteArray): ByteArray {
        calls++
        try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, blob.copyOfRange(1, 13)))
            cipher.updateAAD(purpose)
            return cipher.doFinal(blob, 13, blob.size - 13)
        } catch (e: Exception) {
            throw FfiException.Keystore(detail = "unwrap failed: ${e.javaClass.simpleName}")
        }
    }
}

fun main() {
    val root = Files.createTempDirectory("portal-kotlin").toFile()
    val protectorA = JvmGcmProtector()
    val dirA = File(root, "a").absolutePath
    val windows = PortalDevice.open(dirA, protectorA)
    val phone = PortalDevice.open(File(root, "b").absolutePath, JvmGcmProtector())

    // Reopen: Rust must call back into Kotlin to unwrap the stored key.
    val reopened = PortalDevice.open(dirA, protectorA)
    check(reopened.deviceIdHex() == windows.deviceIdHex()) { "identity changed on reopen" }
    check(protectorA.calls == 2) { "expected protect+unprotect callbacks, got ${protectorA.calls}" }

    // A protector that cannot unwrap must surface as a typed Kotlin exception.
    val wrongKey = runCatching { PortalDevice.open(dirA, JvmGcmProtector()) }.exceptionOrNull()
    check(wrongKey is FfiException.Keystore) { "expected Keystore error, got $wrongKey" }

    val offer = windows.createPairingOffer(listOf(FfiLanHint("192.168.1.10", 47100u)))
    val initiator = windows.startInitiator(offer.qrText)
    val responder = phone.startResponder(offer.qrText)
    responder.readMessage(initiator.writeMessage())
    initiator.readMessage(responder.writeMessage())
    responder.readMessage(initiator.writeMessage())
    check(initiator.phase() == FfiPairingPhase.AWAITING_CONFIRMATION)

    val sas = initiator.sas()!!
    check(sas == responder.sas()) { "SAS mismatch" }
    val peer = responder.confirm(sas)
    initiator.confirm(responder.sas()!!)
    check(peer.deviceIdHex == windows.deviceIdHex())

    val a = initiator.openChannel()
    val b = responder.openChannel()
    val sealed = a.seal("hello phone".toByteArray())
    check(String(b.open(sealed)) == "hello phone")
    val replay = runCatching { b.open(sealed) }.exceptionOrNull()
    check(replay is FfiException.Channel) { "replay was not rejected: $replay" }

    val reused = runCatching { phone.startResponder(offer.qrText) }.exceptionOrNull()
    check(reused is FfiException.Pairing) { "reused QR was not rejected: $reused" }

    root.deleteRecursively()
    println("kotlin_pairing=ok sas=$sas callbacks=${protectorA.calls} replay_rejected=true qr_reuse_rejected=true")
}
