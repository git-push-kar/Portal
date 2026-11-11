package dev.portal.app

import android.content.Context
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.Gravity
import android.view.WindowManager

/** Shows the gate in its open, then hover, state for a few seconds (debug aid). */
object GatePreview {
    fun show(context: Context) {
        if (!Settings.canDrawOverlays(context)) return
        val wm = context.getSystemService(WindowManager::class.java)
        val view = PortalGateView(context).apply {
            mode = PortalGateView.Mode.Open
            label = "Drop to send to ${PortalCore.preferredPeer()?.name ?: "your device"}"
        }
        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.MATCH_PARENT,
            (170 * context.resources.displayMetrics.density).toInt(),
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT,
        ).apply { gravity = Gravity.TOP }
        wm.addView(view, params)
        val main = Handler(Looper.getMainLooper())
        main.postDelayed({ view.mode = PortalGateView.Mode.Hover }, 2500)
        main.postDelayed({ runCatching { wm.removeView(view) } }, 5000)
    }
}
