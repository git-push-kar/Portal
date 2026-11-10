package dev.portal.app

import android.content.Context
import java.io.File
import uniffi.portal_uniffi.PortalDevice

/**
 * Process-wide handle to the shared Rust core.
 *
 * The identity lives under `noBackupFilesDir`: the wrapped key is useless on
 * another device (the Keystore key does not leave this one), so it must never
 * be restored from a backup.
 */
object PortalCore {
    @Volatile
    private var device: PortalDevice? = null

    fun device(context: Context): Result<PortalDevice> = runCatching {
        device ?: synchronized(this) {
            device ?: run {
                val app = context.applicationContext
                val dir = File(app.noBackupFilesDir, "identity")
                PortalDevice.open(dir.absolutePath, AndroidKeystoreProtector(app))
                    .also { device = it }
            }
        }
    }
}
