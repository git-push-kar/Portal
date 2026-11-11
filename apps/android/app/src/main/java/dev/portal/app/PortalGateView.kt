package dev.portal.app

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SweepGradient
import android.view.View
import android.view.animation.LinearInterpolator
import kotlin.math.hypot
import kotlin.math.min

/**
 * The half-circle "portal" that hangs from the top edge while something is
 * being dragged. Purely visual; [GateOverlay] handles the drag events.
 */
class PortalGateView(context: Context) : View(context) {
    enum class Mode { Hidden, Open, Hover, Sent, Failed }

    var mode: Mode = Mode.Hidden
        set(value) {
            field = value
            visibility = if (value == Mode.Hidden) INVISIBLE else VISIBLE
            invalidate()
        }

    var label: String = ""
        set(value) {
            field = value
            invalidate()
        }

    private val density = resources.displayMetrics.density
    private var spin = 0f
    private var pulse = 0f
    private val spinner = ValueAnimator.ofFloat(0f, 360f).apply {
        duration = 2400
        repeatCount = ValueAnimator.INFINITE
        interpolator = LinearInterpolator()
        addUpdateListener {
            spin = it.animatedValue as Float
            pulse = ((spin / 360f) * 2f * Math.PI).let { a -> (kotlin.math.sin(a) * 0.5 + 0.5).toFloat() }
            if (mode != Mode.Hidden) invalidate()
        }
    }

    private val glow = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        maskFilter = BlurMaskFilter(18f * resources.displayMetrics.density, BlurMaskFilter.Blur.NORMAL)
    }
    private val disc = Paint(Paint.ANTI_ALIAS_FLAG)
    private val swirl = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
    }
    private val rim = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        textAlign = Paint.Align.CENTER
        textSize = 13f * resources.displayMetrics.density
        isFakeBoldText = true
    }

    init {
        visibility = INVISIBLE
        setLayerType(LAYER_TYPE_SOFTWARE, null) // BlurMaskFilter needs software
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        spinner.start()
    }

    override fun onDetachedFromWindow() {
        spinner.cancel()
        super.onDetachedFromWindow()
    }

    /** Radius of the portal for the current mode. */
    fun radius(): Float {
        val base = min(width * 0.32f, 120f * density)
        return when (mode) {
            Mode.Hover -> base * (1.12f + 0.03f * pulse)
            Mode.Sent -> base * 1.2f
            else -> base * (1f + 0.02f * pulse)
        }
    }

    /** Horizontal centre of the portal; follows the finger while dragging. */
    var centerX: Float = Float.NaN
        set(value) {
            field = value
            invalidate()
        }

    private fun cx(): Float {
        val r = radius()
        if (centerX.isNaN() || width == 0) return width / 2f
        return centerX.coerceIn(r, (width - r).coerceAtLeast(r))
    }

    /** True if (x, y) is inside the portal mouth. */
    fun contains(x: Float, y: Float): Boolean =
        hypot(x - cx(), y) <= radius() * 1.15f

    override fun onDraw(canvas: Canvas) {
        if (mode == Mode.Hidden) return
        val cx = cx()
        val r = radius()
        val (core, edge, accent) = when (mode) {
            Mode.Failed -> Triple(0xFF2A0610.toInt(), 0xFFFF4D6D.toInt(), 0xFFFFB3C1.toInt())
            Mode.Sent -> Triple(0xFF0B2A3A.toInt(), 0xFF5CF2FF.toInt(), 0xFFFFFFFF.toInt())
            else -> Triple(0xFF12052E.toInt(), 0xFF7C4DFF.toInt(), 0xFF4DE8FF.toInt())
        }

        // Outer glow.
        glow.color = edge
        glow.alpha = (140 + 80 * pulse).toInt()
        canvas.drawCircle(cx, 0f, r * 1.05f, glow)

        // Body: deep core fading to the rim colour.
        disc.shader = RadialGradient(cx, 0f, r, intArrayOf(core, core, edge), floatArrayOf(0f, 0.55f, 1f), Shader.TileMode.CLAMP)
        canvas.drawCircle(cx, 0f, r, disc)

        // Swirl arcs rotating inside the mouth.
        val oval = RectF()
        for (i in 0 until 4) {
            val rr = r * (0.35f + 0.15f * i)
            oval.set(cx - rr, -rr, cx + rr, rr)
            swirl.strokeWidth = (3f + i) * density * 0.6f
            swirl.shader = SweepGradient(cx, 0f, intArrayOf(Color.TRANSPARENT, accent, Color.TRANSPARENT), null)
            swirl.alpha = 110 + 30 * i
            val start = (spin * (if (i % 2 == 0) 1 else -1) * (1f + i * 0.3f)) % 360f
            canvas.drawArc(oval, start, 110f, false, swirl)
        }

        // Bright rim.
        rim.color = accent
        rim.strokeWidth = 2.5f * density
        canvas.drawCircle(cx, 0f, r, rim)

        if (label.isNotEmpty()) {
            canvas.drawText(label, cx, r * 0.55f, text)
        }
    }
}
