package dev.portal.app

import android.content.Context
import android.content.Intent
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import uniffi.portal_uniffi.FfiPeerInfo

/**
 * Publishes each paired computer as a Direct Share target, so from any app's
 * share sheet (WhatsApp, Photos, Files…) the computer is one tap away.
 */
object DirectShare {
    const val CATEGORY = "dev.portal.app.category.SEND_TO_DEVICE"
    private const val PREFIX = "peer-"

    fun publish(context: Context, peers: List<FfiPeerInfo>) {
        runCatching {
            val wanted = peers.take(ShortcutManagerCompat.getMaxShortcutCountPerActivity(context).coerceAtMost(4))
            val existing = ShortcutManagerCompat.getDynamicShortcuts(context).map { it.id }
            val stale = existing.filter { id -> id.startsWith(PREFIX) && wanted.none { PREFIX + it.deviceIdHex == id } }
            if (stale.isNotEmpty()) ShortcutManagerCompat.removeLongLivedShortcuts(context, stale)
            wanted.forEachIndexed { rank, peer ->
                val shortcut = ShortcutInfoCompat.Builder(context, PREFIX + peer.deviceIdHex)
                    .setShortLabel(peer.name)
                    .setLongLabel("Send to ${peer.name} with Portal")
                    .setIcon(IconCompat.createWithResource(context, R.drawable.ic_launcher))
                    .setIntent(Intent(context, ShareActivity::class.java).setAction(Intent.ACTION_DEFAULT))
                    .setCategories(setOf(CATEGORY))
                    .setLongLived(true)
                    .setRank(rank)
                    .build()
                ShortcutManagerCompat.pushDynamicShortcut(context, shortcut)
            }
        }
    }

    /** The device a Direct Share choice points at, if the share came that way. */
    fun peerFrom(intent: Intent?): String? =
        intent?.getStringExtra(ShortcutManagerCompat.EXTRA_SHORTCUT_ID)
            ?.takeIf { it.startsWith(PREFIX) }?.removePrefix(PREFIX)
}
