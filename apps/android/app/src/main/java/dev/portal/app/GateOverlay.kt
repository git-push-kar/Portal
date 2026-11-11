package dev.portal.app

import android.content.Context
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.DragEvent
import android.view.Gravity
import android.view.WindowManager
import android.widget.FrameLayout
import java.util.concurrent.Executors

/**
 * The drag-to-send gate.
 *
 * A 1-pixel overlay strip stays at the top of the screen. When any app starts
 * a global drag (Android only routes drags to other windows when the source
 * sets DRAG_FLAG_GLOBAL — see docs/spikes/R1-android-drag.md), the strip opens
 * into a half-circle portal. Dropping onto it sends the item to the chosen
 * paired device. Nothing is read until the user drops on the portal.
 */
class GateOverlay(private val context: Context) {
    private val wm = context.getSystemService(WindowManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val io = Executors.newSingleThreadExecutor()
    private val gate = PortalGateView(context)
    private val root = FrameLayout(context).apply {
        addView(gate, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
    }
    private val density = context.resources.displayMetrics.density
    private val collapsedHeight = 1
    private val openHeight = (170 * density).toInt()
    private var attached = false
    private var open = false

    private val params = WindowManager.LayoutParams(
        WindowManager.LayoutParams.MATCH_PARENT,
        collapsedHeight,
        WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
            WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or
            WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
        PixelFormat.TRANSLUCENT,
    ).apply {
        gravity = Gravity.TOP
        title = "Portal gate"
    }

    fun attach(): Boolean {
        if (attached) return true
        if (!Settings.canDrawOverlays(context)) return false
        root.setOnDragListener { _, event -> onDrag(event) }
        return runCatching { wm.addView(root, params) }.onSuccess { attached = true }.isSuccess
    }

    fun detach() {
        if (!attached) return
        runCatching { wm.removeView(root) }
        attached = false
    }

    private fun setOpen(value: Boolean) {
        if (open == value) return
        open = value
        params.height = if (value) openHeight else collapsedHeight
        runCatching { wm.updateViewLayout(root, params) }
    }

    private fun onDrag(event: DragEvent): Boolean {
        when (event.action) {
            DragEvent.ACTION_DRAG_STARTED -> {
                if (PortalCore.state.value.peers.isEmpty()) return false
                when (GateDrop.kind(event.clipDescription)) {
                    // App icons and shortcuts: nothing to send.
                    GateDrop.Kind.Unsupported -> return false
                    // Files need the drag's read grant, which only an
                    // Activity can take; it shows its own portal.
                    GateDrop.Kind.Files -> {
                        GateDropActivity.open(context)
                        return false
                    }
                    GateDrop.Kind.Text -> {}
                }
                // Arm the band invisibly. The portal appears only when the
                // dragged item actually reaches the top of the screen.
                setOpen(true)
                gate.label = "Drop to send to ${PortalCore.preferredPeer()?.name ?: "your device"}"
                gate.mode = PortalGateView.Mode.Hidden
                return true
            }
            DragEvent.ACTION_DRAG_LOCATION -> {
                // The whole band at the top is the drop zone; the portal
                // follows the finger so it opens right where the item is.
                gate.centerX = event.x
                gate.mode = PortalGateView.Mode.Hover
                return true
            }
            DragEvent.ACTION_DRAG_ENTERED -> {
                gate.centerX = event.x
                gate.mode = PortalGateView.Mode.Hover
                return true
            }
            DragEvent.ACTION_DRAG_EXITED -> {
                if (gate.mode == PortalGateView.Mode.Hover) gate.mode = PortalGateView.Mode.Hidden
                return true
            }
            DragEvent.ACTION_DROP -> {
                gate.centerX = event.x
                val items = GateDrop.extract(context, event)
                if (items.isEmpty()) {
                    flash(PortalGateView.Mode.Failed, "Nothing Portal can send")
                    return false
                }
                gate.label = "Sending…"
                gate.mode = PortalGateView.Mode.Sent
                io.execute {
                    val result = PortalCore.sendDropped(context, items)
                    main.post {
                        result.fold(
                            onSuccess = { flash(PortalGateView.Mode.Sent, "Sent through the portal") },
                            onFailure = { flash(PortalGateView.Mode.Failed, it.userMessage()) },
                        )
                    }
                }
                return true
            }
            DragEvent.ACTION_DRAG_ENDED -> {
                // Keep the gate open briefly if a send result is about to show.
                if (gate.mode != PortalGateView.Mode.Sent) {
                    gate.mode = PortalGateView.Mode.Hidden
                    setOpen(false)
                }
                return true
            }
        }
        return false
    }

    private fun flash(mode: PortalGateView.Mode, label: String) {
        gate.mode = mode
        gate.label = label
        main.postDelayed({
            gate.mode = PortalGateView.Mode.Hidden
            gate.label = ""
            setOpen(false)
        }, if (mode == PortalGateView.Mode.Failed) 2200 else 1200)
    }
}
