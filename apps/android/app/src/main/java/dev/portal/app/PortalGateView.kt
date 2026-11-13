package dev.portal.app

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import android.graphics.SweepGradient
import android.graphics.Typeface
import android.view.View
import android.view.animation.LinearInterpolator
import android.view.animation.OvershootInterpolator
import kotlin.math.hypot
import kotlin.math.min

/**
 * The half-circle "portal" that hangs from the top edge while something is
 * being dragged. Purely visual; [GateOverlay] handles the drag events.
 *
 * It is a dark lens: colour flows around the inside of its rim, a hairline
 * of light holds the edge, and a soft glow spills outside it. It springs
 * open when it appears and pops when something goes through.
 */
class PortalGateView(context: Context) : View(context) {
    enum class Mode { Hidden, Open, Hover, Sent, Failed }

    var mode: Mode = Mode.Hidden
        set(value) {
            val was = field
            field = value
            visibility = if (value == Mode.Hidden) INVISIBLE else VISIBLE
            if (value != Mode.Hidden && was == Mode.Hidden) spring(from = 0f)
            if (value == Mode.Sent && was != Mode.Sent && was != Mode.Hidden) spring(from = 0.9f)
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

    /** Size relative to fully open; animated by [spring]. */
    private var grow = 1f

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
    private var opener: ValueAnimator? = null

    private fun spring(from: Float) {
        opener?.cancel()
        grow = from
        opener = ValueAnimator.ofFloat(from, 1f).apply {
            duration = 340
            interpolator = OvershootInterpolator(1.4f)
            addUpdateListener {
                grow = it.animatedValue as Float
                invalidate()
            }
            start()
        }
    }

    private val glow = Paint(Paint.ANTI_ALIAS_FLAG)
    private val disc = Paint(Paint.ANTI_ALIAS_FLAG)
    private val flow = Paint(Paint.ANTI_ALIAS_FLAG)
    private val shade = Paint(Paint.ANTI_ALIAS_FLAG)
    private val rim = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        textAlign = Paint.Align.CENTER
        textSize = 13f * resources.displayMetrics.density
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    }
    private val turn = Matrix()

    init {
        visibility = INVISIBLE
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        spinner.start()
    }

    override fun onDetachedFromWindow() {
        spinner.cancel()
        opener?.cancel()
        super.onDetachedFromWindow()
    }

    /** Radius of the portal for the current mode (fully open). */
    fun radius(): Float {
        val base = min(width * 0.32f, 120f * density)
        return when (mode) {
            Mode.Hover -> base * (1.12f + 0.02f * pulse)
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
        if (mode == Mode.Hidden || grow <= 0.02f) return
        val cx = cx()
        val r = radius() * grow
        // core: the dark centre; a, b: the two colours that flow around the rim.
        val (core, a, b) = when (mode) {
            Mode.Failed -> Triple(0xFF12070A.toInt(), 0xFFFF6B81.toInt(), 0xFFFFB199.toInt())
            Mode.Sent -> Triple(0xFF06100E.toInt(), 0xFF4ADE9B.toInt(), 0xFF5CE1FF.toInt())
            else -> Triple(0xFF07070C.toInt(), 0xFF8B7CFF.toInt(), 0xFF5CE1FF.toInt())
        }
        val fade = (grow.coerceIn(0f, 1f) * 255).toInt()
        turn.setRotate(spin, cx, 0f)

        // Soft glow outside the rim.
        val reach = r + 26f * density
        glow.shader = RadialGradient(
            cx, 0f, reach,
            intArrayOf(withAlpha(a, 0), withAlpha(a, (96 + 40 * pulse).toInt()), withAlpha(b, 28), withAlpha(b, 0)),
            floatArrayOf(0f, r / reach, r / reach + (1f - r / reach) * 0.45f, 1f),
            Shader.TileMode.CLAMP,
        )
        glow.alpha = fade
        canvas.drawCircle(cx, 0f, reach, glow)

        // Lens.
        disc.color = core
        disc.alpha = fade
        canvas.drawCircle(cx, 0f, r, disc)

        // Colour flowing around the lens, then shaded away towards the
        // centre so it only hugs the inside of the rim.
        flow.shader = SweepGradient(cx, 0f, intArrayOf(a, b, a, b, a), null).apply { setLocalMatrix(turn) }
        flow.alpha = (fade * 0.62f).toInt()
        canvas.drawCircle(cx, 0f, r, flow)
        shade.shader = RadialGradient(
            cx, 0f, r,
            intArrayOf(core, core, withAlpha(core, 170), withAlpha(core, 0)),
            floatArrayOf(0f, 0.5f, 0.76f, 1f),
            Shader.TileMode.CLAMP,
        )
        shade.alpha = fade
        canvas.drawCircle(cx, 0f, r, shade)

        // Hairline of light on the edge.
        rim.shader = SweepGradient(
            cx, 0f,
            intArrayOf(lighten(a), lighten(b), lighten(a), lighten(b), lighten(a)),
            null,
        ).apply { setLocalMatrix(turn) }
        rim.strokeWidth = 1.5f * density
        rim.alpha = fade
        canvas.drawCircle(cx, 0f, r - rim.strokeWidth / 2f, rim)

        // The label waits until the mouth is wide enough to hold it.
        if (label.isNotEmpty() && grow > 0.92f) {
            canvas.drawText(label, cx, r * 0.5f, text)
        }
    }

    private fun withAlpha(color: Int, alpha: Int): Int =
        Color.argb(alpha.coerceIn(0, 255), Color.red(color), Color.green(color), Color.blue(color))

    /** Mixes a colour 45% of the way to white. */
    private fun lighten(color: Int): Int = Color.rgb(
        Color.red(color) + ((255 - Color.red(color)) * 0.45f).toInt(),
        Color.green(color) + ((255 - Color.green(color)) * 0.45f).toInt(),
        Color.blue(color) + ((255 - Color.blue(color)) * 0.45f).toInt(),
    )
}
