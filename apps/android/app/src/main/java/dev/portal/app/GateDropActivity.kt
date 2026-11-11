package dev.portal.app

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.DragEvent
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.FrameLayout
import java.util.concurrent.Executors

/**
 * Receives file drops for the gate.
 *
 * Files dragged from another app arrive as content URIs that can only be read
 * after calling [requestDragAndDropPermissions], which exists only on
 * Activities. When the overlay sees a drag that carries files it opens this
 * transparent Activity; Android sends DRAG_STARTED to windows that appear
 * during a drag, so the portal shown here becomes the drop target. The files
 * are copied while the grant is held, then sent from the copy.
 */
class GateDropActivity : Activity() {
    private val main = Handler(Looper.getMainLooper())
    private val io = Executors.newSingleThreadExecutor()
    private lateinit var gate: PortalGateView
    private var dropped = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        overridePendingTransition(0, 0)
        window.addFlags(
            WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
        )
        gate = PortalGateView(this).apply {
            // Invisible until the dragged file reaches the top band.
            mode = PortalGateView.Mode.Hidden
            label = "Drop to send to ${PortalCore.preferredPeer()?.name ?: "your device"}"
        }
        val root = FrameLayout(this)
        root.addView(
            gate,
            FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, (170 * resources.displayMetrics.density).toInt()),
        )
        root.setOnDragListener { _, event -> onDrag(event) }
        setContentView(root)
        // Only the band at the top is ours: drops anywhere else still reach
        // the app underneath.
        window.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, (170 * resources.displayMetrics.density).toInt())
        window.setGravity(android.view.Gravity.TOP)
        // If no drag reaches us (it ended before we appeared), go away.
        main.postDelayed({ if (!dropped) finishQuietly() }, 15_000)
    }

    private fun onDrag(event: DragEvent): Boolean {
        when (event.action) {
            DragEvent.ACTION_DRAG_STARTED -> return GateDrop.kind(event.clipDescription) == GateDrop.Kind.Files
            DragEvent.ACTION_DRAG_LOCATION -> {
                // The whole band at the top is the drop zone; the portal
                // follows the finger so it opens right where the item is.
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
                dropped = true
                val permissions = requestDragAndDropPermissions(event)
                gate.label = "Opening…"
                gate.mode = PortalGateView.Mode.Sent
                // Copy now (the grant is held), send from the copy afterwards.
                val items = runCatching { GateDrop.extract(this, event) }.getOrDefault(emptyList())
                permissions?.release()
                if (items.isEmpty()) {
                    flash(PortalGateView.Mode.Failed, "This app does not share files by drag — use Share")
                    return true
                }
                gate.label = "Sending…"
                io.execute {
                    val result = PortalCore.sendDropped(this, items)
                    main.post {
                        result.fold(
                            onSuccess = { flash(PortalGateView.Mode.Sent, "Through the portal") },
                            onFailure = { flash(PortalGateView.Mode.Failed, it.userMessage()) },
                        )
                    }
                }
                return true
            }
            DragEvent.ACTION_DRAG_ENDED -> {
                if (!dropped) finishQuietly()
                return true
            }
        }
        return true
    }

    private fun flash(mode: PortalGateView.Mode, label: String) {
        gate.mode = mode
        gate.label = label
        main.postDelayed({ finishQuietly() }, if (mode == PortalGateView.Mode.Failed) 2600 else 1300)
    }

    private fun finishQuietly() {
        if (isFinishing) return
        finish()
        overridePendingTransition(0, 0)
    }

    companion object {
        fun open(context: Context) {
            context.startActivity(
                Intent(context, GateDropActivity::class.java).addFlags(
                    Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION or
                        Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS,
                ),
            )
        }
    }
}
