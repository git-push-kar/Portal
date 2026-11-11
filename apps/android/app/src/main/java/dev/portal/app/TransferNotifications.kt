package dev.portal.app

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Handler
import android.os.Looper
import android.text.format.Formatter
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import uniffi.portal_uniffi.FfiOfferItem

/**
 * Incoming-file notifications:
 * - a request with Allow / Always allow / Deny,
 * - progress, only if the transfer is still running after a second,
 * - a "received" notification that opens the inbox.
 */
object TransferNotifications {
    private const val PROGRESS_DELAY_MS = 1000L
    private val main = Handler(Looper.getMainLooper())
    private val progressShown = mutableSetOf<ULong>()
    private val finished = mutableSetOf<ULong>()

    private fun requestId(id: ULong) = 20_000 + (id % 10_000u).toInt()
    private fun transferId(id: ULong) = 40_000 + (id % 10_000u).toInt()

    fun request(context: Context, id: ULong, from: String, items: List<FfiOfferItem>, total: ULong) {
        Notifications.ensureChannels(context)
        val size = Formatter.formatShortFileSize(context, total.toLong())
        val names = items.take(4).joinToString("\n") { (if (it.risky) "⚠ " else "") + it.name }
        val more = if (items.size > 4) "\n…and ${items.size - 4} more" else ""
        val risky = items.any { it.risky }
        fun action(answer: String, code: Int) = PendingIntent.getBroadcast(
            context, requestId(id) * 4 + code,
            Intent(context, RequestReceiver::class.java)
                .setAction(answer)
                .putExtra(RequestReceiver.EXTRA_ID, id.toLong()),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val open = PendingIntent.getActivity(
            context, requestId(id), Intent(context, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val builder = NotificationCompat.Builder(context, Notifications.CHANNEL_REQUESTS)
            .setSmallIcon(R.drawable.ic_portal)
            .setColor(0xFF7C4DFF.toInt())
            .setContentTitle("$from wants to send ${items.size} file${if (items.size == 1) "" else "s"}")
            .setContentText("$size through the portal")
            .setStyle(
                NotificationCompat.BigTextStyle().bigText(
                    "$size through the portal\n$names$more" +
                        if (risky) "\nContains a potentially unsafe file. Portal never opens files for you." else "",
                ),
            )
            .setContentIntent(open)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(NotificationCompat.CATEGORY_CALL)
            .setOngoing(true)
            .setTimeoutAfter(110_000)
            .addAction(0, "Allow", action(RequestReceiver.ALLOW, 0))
            .addAction(0, "Deny", action(RequestReceiver.DENY, 2))
        // "Always allow" is offered only when nothing risky is included.
        if (!risky) builder.addAction(0, "Always allow", action(RequestReceiver.ALWAYS, 1))
        Notifications.post(context, requestId(id), builder.build())
    }

    fun clearRequest(context: Context, id: ULong) {
        NotificationManagerCompat.from(context).cancel(requestId(id))
    }

    fun started(context: Context, id: ULong, from: String, total: ULong) {
        main.postDelayed({
            if (id !in finished) {
                progressShown += id
                progress(context, id, from, 0u, total)
            }
        }, PROGRESS_DELAY_MS)
    }

    fun progress(context: Context, id: ULong, from: String, done: ULong, total: ULong) {
        if (id !in progressShown || id in finished) return
        val pct = if (total > 0u) ((done.toDouble() / total.toDouble()) * 100).toInt() else 100
        val n = NotificationCompat.Builder(context, Notifications.CHANNEL_PROGRESS)
            .setSmallIcon(R.drawable.ic_portal)
            .setColor(0xFF4DE8FF.toInt())
            .setContentTitle("Coming through the portal…")
            .setContentText(
                "from $from · ${Formatter.formatShortFileSize(context, done.toLong())} of " +
                    Formatter.formatShortFileSize(context, total.toLong()),
            )
            .setProgress(100, pct, false)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .build()
        Notifications.post(context, transferId(id), n)
    }

    /**
     * "Received" notification. It previews the first file (a PDF's first page,
     * or an image/video thumbnail) and tapping it opens that file directly in
     * the phone's viewer. Risky files never open on tap; several files get an
     * extra action that opens the list in Portal.
     */
    fun completed(context: Context, id: ULong, from: String, files: List<SavedFile>) {
        finished += id
        progressShown -= id
        val openApp = PendingIntent.getActivity(
            context, transferId(id), Intent(context, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val first = files.firstOrNull { it.uri != null && !it.risky }
        val mime = first?.uri?.let { runCatching { context.contentResolver.getType(it) }.getOrNull() }
        val openFile = first?.uri?.let { uri ->
            val view = Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, mime ?: "*/*")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            // Let the user pick a viewer if none is set as default.
            val chooser = Intent.createChooser(view, "Open ${first.name}")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            PendingIntent.getActivity(
                context, transferId(id) + 1,
                if (view.resolveActivity(context.packageManager) != null) view else chooser,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        }
        val preview = first?.uri?.let { Previews.load(context, it, mime) }

        val names = files.take(5).joinToString("\n") { it.name }
        val builder = NotificationCompat.Builder(context, Notifications.CHANNEL_RECEIVED)
            .setSmallIcon(R.drawable.ic_portal)
            .setColor(0xFF7C4DFF.toInt())
            .setContentTitle(
                if (files.size == 1) files[0].name else "Received ${files.size} files",
            )
            .setContentText(
                if (files.size == 1) "from $from · tap to open" else "from $from · tap to open ${first?.name ?: "them"}",
            )
            .setContentIntent(openFile ?: openApp)
            .setAutoCancel(true)
        if (preview != null) {
            builder.setLargeIcon(preview)
                .setStyle(
                    NotificationCompat.BigPictureStyle()
                        .bigPicture(preview)
                        .bigLargeIcon(null as android.graphics.Bitmap?)
                        .setSummaryText("from $from"),
                )
        } else {
            builder.setStyle(NotificationCompat.BigTextStyle().bigText("$names\nSaved in Downloads/Portal"))
        }
        if (openFile != null) builder.addAction(0, "Open", openFile)
        if (files.size > 1 || openFile == null) builder.addAction(0, "Show in Portal", openApp)
        Notifications.post(context, transferId(id), builder.build())
    }

    fun failed(context: Context, id: ULong) {
        finished += id
        progressShown -= id
        NotificationManagerCompat.from(context).cancel(transferId(id))
    }
}

/** Allow / Always allow / Deny on a request notification. */
class RequestReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getLongExtra(EXTRA_ID, -1).takeIf { it >= 0 }?.toULong() ?: return
        when (intent.action) {
            ALLOW -> PortalCore.respond(context, id, accept = true, always = false)
            ALWAYS -> PortalCore.respond(context, id, accept = true, always = true)
            DENY -> PortalCore.respond(context, id, accept = false, always = false)
        }
    }

    companion object {
        const val EXTRA_ID = "transfer"
        const val ALLOW = "dev.portal.app.ALLOW"
        const val ALWAYS = "dev.portal.app.ALWAYS"
        const val DENY = "dev.portal.app.DENY"
    }
}
