package dev.portal.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ClipData
import android.content.Intent
import android.graphics.Color
import android.graphics.PixelFormat
import android.os.Build
import android.os.IBinder
import android.util.Log
import android.view.DragEvent
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.TextView

class DragProbeService : Service() {
    private lateinit var windowManager: WindowManager
    private var overlay: View? = null

    override fun onCreate() {
        super.onCreate()
        windowManager = getSystemService(WINDOW_SERVICE) as WindowManager
        createNotificationChannel()
        startForeground(NOTIFICATION_ID, buildNotification())
        addOverlay()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int = START_NOT_STICKY

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        removeOverlay()
        super.onDestroy()
    }

    private fun addOverlay() {
        if (overlay != null) return

        val density = resources.displayMetrics.density
        val width = (96 * density).toInt()
        val label = TextView(this).apply {
            text = "Drop for Portal"
            textSize = 13f
            setTextColor(Color.WHITE)
            gravity = Gravity.CENTER
            setBackgroundColor(Color.argb(200, 29, 78, 137))
            setPadding(8, 24, 8, 24)
        }

        label.setOnDragListener { view, event ->
            when (event.action) {
                DragEvent.ACTION_DRAG_STARTED -> {
                    Log.i(TAG, "drag_started mime=${describeMime(event)}")
                    true
                }
                DragEvent.ACTION_DRAG_ENTERED -> {
                    Log.i(TAG, "drag_entered")
                    (view as TextView).text = "Release to inspect"
                    true
                }
                DragEvent.ACTION_DRAG_EXITED -> {
                    Log.i(TAG, "drag_exited")
                    (view as TextView).text = "Drop for Portal"
                    true
                }
                DragEvent.ACTION_DROP -> {
                    val clip = event.clipData
                    Log.i(TAG, "drop_received mime=${describeMime(event)} ${describeClip(clip)}")
                    (view as TextView).text = "Drop received: ${clip?.itemCount ?: 0}"
                    view.postDelayed({ (view as TextView).text = "Drop for Portal" }, 2_000)
                    true
                }
                DragEvent.ACTION_DRAG_ENDED -> {
                    Log.i(TAG, "drag_ended result=${event.result}")
                    (view as TextView).text = "Drop for Portal"
                    true
                }
                else -> false
            }
        }

        val params = WindowManager.LayoutParams(
            width,
            WindowManager.LayoutParams.MATCH_PARENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.END or Gravity.CENTER_VERTICAL
        }

        windowManager.addView(label, params)
        overlay = label
        Log.i(TAG, "overlay_registered")
    }

    private fun removeOverlay() {
        overlay?.let {
            runCatching { windowManager.removeView(it) }
        }
        overlay = null
    }

    private fun describeMime(event: DragEvent): String {
        val description = event.clipDescription ?: return "none"
        return (0 until description.mimeTypeCount).joinToString(",") { description.getMimeType(it) }
    }

    private fun describeClip(clip: ClipData?): String {
        if (clip == null) return "clip=null"
        val items = (0 until clip.itemCount).joinToString(";") { index ->
            val item = clip.getItemAt(index)
            "item[$index] uri=${item.uri != null} text=${item.text != null} html=${item.htmlText != null}"
        }
        return "count=${clip.itemCount} $items"
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = getSystemService(NotificationManager::class.java)
        val channel = NotificationChannel(
            CHANNEL_ID,
            "Portal drag probe",
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = "Phase 0 drag-and-drop probe"
        }
        manager.createNotificationChannel(channel)
    }

    private fun buildNotification(): Notification {
        val intent = Intent(this, MainActivity::class.java)
        val pending = PendingIntent.getActivity(
            this,
            0,
            intent,
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        return Notification.Builder(this, CHANNEL_ID)
            .setContentTitle("Portal drag probe")
            .setContentText("Waiting for a drop on the right edge")
            .setSmallIcon(R.drawable.ic_portal)
            .setContentIntent(pending)
            .setOngoing(true)
            .build()
    }

    companion object {
        private const val TAG = "PortalDragProbe"
        private const val CHANNEL_ID = "portal_drag_probe"
        private const val NOTIFICATION_ID = 1
    }
}
