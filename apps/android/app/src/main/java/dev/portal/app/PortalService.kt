package dev.portal.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/**
 * Keeps the node listening while Portal is in the background and hosts the
 * drag gate overlay. Runs as a connected-device foreground service with a
 * low-priority, always-visible notification.
 */
class PortalService : Service() {
    private var gate: GateOverlay? = null
    private var multicast: android.net.wifi.WifiManager.MulticastLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        Notifications.ensureChannels(this)
        ServiceCompat.startForeground(
            this,
            Notifications.ID_SERVICE,
            serviceNotification(),
            if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0,
        )
        PortalCore.startAsync(this)
        // Lets LAN discovery beacons from paired computers reach Portal.
        multicast = runCatching {
            getSystemService(android.net.wifi.WifiManager::class.java)
                .createMulticastLock("portal-discovery")
                .apply { setReferenceCounted(false); acquire() }
        }.getOrNull()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                stopSelf()
                return START_NOT_STICKY
            }
            else -> refreshGate()
        }
        return START_STICKY
    }

    private fun refreshGate() {
        if (gate == null) gate = GateOverlay(this)
        gate?.attach()
    }

    override fun onDestroy() {
        runCatching { multicast?.release() }
        gate?.detach()
        gate = null
        super.onDestroy()
    }

    private fun serviceNotification(): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, PortalService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, Notifications.CHANNEL_SERVICE)
            .setSmallIcon(R.drawable.ic_portal)
            .setContentTitle("Portal is open")
            .setContentText("Drag anything to the top of the screen to send it")
            .setContentIntent(open)
            .setOngoing(true)
            .setPriority(NotificationCompat.PRIORITY_MIN)
            .addAction(0, "Close portal", stop)
            .build()
    }

    companion object {
        const val ACTION_STOP = "dev.portal.app.STOP"

        fun start(context: Context) {
            ContextCompat.startForegroundService(context, Intent(context, PortalService::class.java))
        }
    }
}

/** Notification channels and the "received" notifications. */
object Notifications {
    const val CHANNEL_SERVICE = "portal.service"
    const val CHANNEL_RECEIVED = "portal.received"
    const val CHANNEL_REQUESTS = "portal.requests"
    const val CHANNEL_PROGRESS = "portal.progress"
    const val ID_SERVICE = 1

    private val nextId = java.util.concurrent.atomic.AtomicInteger(1000)

    /** A received text or link, with Copy (and Open for links). */
    fun received(context: Context, from: String, text: String, isLink: Boolean) {
        ensureChannels(context)
        val id = nextId.incrementAndGet()
        val copy = PendingIntent.getBroadcast(
            context, id,
            Intent(context, CopyReceiver::class.java)
                .putExtra(CopyReceiver.EXTRA_TEXT, text)
                .putExtra(CopyReceiver.EXTRA_NOTIFICATION, id),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val openApp = PendingIntent.getActivity(
            context, id, Intent(context, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val builder = NotificationCompat.Builder(context, CHANNEL_RECEIVED)
            .setSmallIcon(R.drawable.ic_portal)
            .setContentTitle(if (isLink) "Link came through the portal" else "Text came through the portal")
            .setContentText(text)
            .setSubText("from $from")
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setContentIntent(openApp)
            .setAutoCancel(true)
            .setColor(0xFF7C4DFF.toInt())
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .addAction(0, "Copy", copy)
        if (isLink) {
            val view = PendingIntent.getActivity(
                context, id + 1,
                Intent(Intent.ACTION_VIEW, android.net.Uri.parse(text)),
                PendingIntent.FLAG_IMMUTABLE,
            )
            builder.addAction(0, "Open", view)
        }
        post(context, id, builder.build())
    }

    /** True if Portal's notifications can actually appear. */
    fun enabled(context: Context, channel: String = CHANNEL_RECEIVED): Boolean {
        val nm = context.getSystemService(NotificationManager::class.java)
        if (!nm.areNotificationsEnabled()) return false
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) !=
            android.content.pm.PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        return nm.getNotificationChannel(channel)?.importance != NotificationManager.IMPORTANCE_NONE
    }

    /**
     * Posts a notification. If notifications are blocked, the same title and
     * text appear as a toast instead, so nothing arrives silently.
     */
    fun post(context: Context, id: Int, notification: Notification) {
        val channel = notification.channelId ?: CHANNEL_RECEIVED
        if (enabled(context, channel)) {
            context.getSystemService(NotificationManager::class.java).notify(id, notification)
            return
        }
        if (channel == CHANNEL_PROGRESS || channel == CHANNEL_SERVICE) return
        val title = notification.extras.getCharSequence(Notification.EXTRA_TITLE) ?: "Portal"
        val text = notification.extras.getCharSequence(Notification.EXTRA_TEXT) ?: ""
        android.os.Handler(android.os.Looper.getMainLooper()).post {
            android.widget.Toast.makeText(context, "$title\n$text", android.widget.Toast.LENGTH_LONG).show()
        }
    }

    fun ensureChannels(context: Context) {
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_SERVICE, "Portal running", NotificationManager.IMPORTANCE_MIN).apply {
                description = "Shown while Portal can receive and the drag gate is active"
            },
        )
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_RECEIVED, "Received items", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Text, links, and files that arrive through the portal"
            },
        )
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_REQUESTS, "Incoming file requests", NotificationManager.IMPORTANCE_HIGH).apply {
                description = "Ask before accepting files from a paired device"
            },
        )
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_PROGRESS, "Transfers in progress", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Progress of files coming through the portal"
            },
        )
    }
}
