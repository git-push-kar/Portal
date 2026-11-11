package dev.portal.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/**
 * Restarts Portal's background service after a reboot or an app update, so
 * the portal gate and receiving work without opening the app. (Android only
 * delivers these to apps that have been opened at least once.)
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_LOCKED_BOOT_COMPLETED,
            Intent.ACTION_MY_PACKAGE_REPLACED,
            -> runCatching { PortalService.start(context) }
        }
    }
}
