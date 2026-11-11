package dev.portal.app

import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.widget.Toast
import androidx.core.app.NotificationManagerCompat

/** "Copy" action on a received-text notification. */
class CopyReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val text = intent.getStringExtra(EXTRA_TEXT) ?: return
        context.getSystemService(ClipboardManager::class.java)
            .setPrimaryClip(ClipData.newPlainText("Portal", text))
        Toast.makeText(context, "Copied", Toast.LENGTH_SHORT).show()
        val id = intent.getIntExtra(EXTRA_NOTIFICATION, 0)
        if (id != 0) NotificationManagerCompat.from(context).cancel(id)
    }

    companion object {
        const val EXTRA_TEXT = "text"
        const val EXTRA_NOTIFICATION = "notification"
    }
}
