package dev.portal.app

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SweepGradient
import android.graphics.Typeface
import android.view.View
import android.view.animation.LinearInterpolator
import android.view.animation.OvershootInterpolator
import androidx.compose.ui.graphics.toArgb
import kotlin.math.hypot
import kotlin.math.min

/**
 * The half-circle "portal" that hangs from the top edge while something is
 * being dragged. Purely visual; [GateOverlay] handles the drag events.
 *
 * It is a dark lens: the theme's colours drift slowly round the inside of
 * its rim, a hairline of light holds the edge, and a faint glow spills
 * outside it. It eases open when it appears and settles when something
 * goes through. With the Horizon shape (see [Appearance]) the same lens is
 * a half oval spanning the whole top edge, centred on the screen.
 */
class PortalGateView(context: Context) : View(context) {
    enum class Mode { Hidden, Open, Hover, Sent, Failed }

    var mode: Mode = Mode.Hidden
        set(value) {
            val was = field
            field = value
            visibility = if (value == Mode.Hidden) INVISIBLE else VISIBLE
            if (value != Mode.Hidden && was == Mode.Hidden) spring(from = 0f)
            if (value == Mode.Sent && was != Mode.Sent && was != Mode.Hidden) spring(from = 0.95f)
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
        duration = 6000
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
            duration = 380
            interpolator = OvershootInterpolator(0.7f)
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
        color = 0xFFE9EBF2.toInt()
        textAlign = Paint.Align.CENTER
        textSize = 13f * resources.displayMetrics.density
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    }
    private val turn = Matrix()

    init {
        visibility = INVISIBLE
        Appearance.init(context)
    }

    private val horizon get() = Appearance.shape == GateShape.Horizon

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
        if (horizon || centerX.isNaN() || width == 0) return width / 2f
        return centerX.coerceIn(r, (width - r).coerceAtLeast(r))
    }

    /** Half the width of the open shape: the radius, or half the screen. */
    private fun across(): Float = if (horizon) width / 2f else radius()

    /** True if (x, y) is inside the portal mouth. */
    fun contains(x: Float, y: Float): Boolean {
        val dx = (x - cx()) / across()
        val dy = y / radius()
        return hypot(dx, dy) <= 1.15f
    }

    override fun onDraw(canvas: Canvas) {
        if (mode == Mode.Hidden || grow <= 0.02f) return
        val cx = cx()
        // Down and across. The portal grows from its centre; the horizon
        // spreads down from a line along the top edge.
        val ry = radius() * grow
        val rx = if (horizon) across() * (0.85f + 0.15f * grow.coerceAtMost(1f)) else ry
        val p = Appearance.palette
        // core: the dark centre; a, b: the two colours that drift round the rim.
        val (core, a, b) = when (mode) {
            Mode.Failed -> Triple(0xFF120809.toInt(), p.failA.toArgb(), p.failB.toArgb())
            Mode.Sent -> Triple(0xFF07100D.toInt(), p.sentA.toArgb(), p.sentB.toArgb())
            else -> Triple(p.core.toArgb(), p.a.toArgb(), p.b.toArgb())
        }
        val light = p.glint.toArgb()
        val fade = (grow.coerceIn(0f, 1f) * 255).toInt()

        // Glow, lens and colour are drawn as circles of radius ry, stretched
        // across into the oval for the horizon.
        canvas.save()
        canvas.translate(cx, 0f)
        canvas.scale(rx / ry, 1f)
        turn.setRotate(spin, 0f, 0f)

        // Faint glow outside the rim.
        val reach = ry + 26f * density
        glow.shader = RadialGradient(
            0f, 0f, reach,
            intArrayOf(withAlpha(a, 0), withAlpha(a, (70 + 20 * pulse).toInt()), withAlpha(b, 18), withAlpha(b, 0)),
            floatArrayOf(0f, ry / reach, ry / reach + (1f - ry / reach) * 0.4f, 1f),
            Shader.TileMode.CLAMP,
        )
        glow.alpha = fade
        canvas.drawCircle(0f, 0f, reach, glow)

        // Lens.
        disc.color = core
        disc.alpha = fade
        canvas.drawCircle(0f, 0f, ry, disc)

        // Colour drifting round the lens, then shaded away towards the
        // centre so it rests in a thin band inside the rim.
        flow.shader = SweepGradient(0f, 0f, intArrayOf(a, b, a, b, a), null).apply { setLocalMatrix(turn) }
        flow.alpha = (fade * 0.5f).toInt()
        canvas.drawCircle(0f, 0f, ry, flow)
        shade.shader = RadialGradient(
            0f, 0f, ry,
            intArrayOf(core, core, withAlpha(core, 190), withAlpha(core, 0)),
            floatArrayOf(0f, 0.56f, 0.8f, 1f),
            Shader.TileMode.CLAMP,
        )
        shade.alpha = fade
        canvas.drawCircle(0f, 0f, ry, shade)
        canvas.restore()

        // Hairline of warm light on the edge (unstretched, so it stays thin).
        rim.strokeWidth = 1.25f * density
        val inset = rim.strokeWidth / 2f
        val edge = RectF(cx - rx + inset, -ry + inset, cx + rx - inset, ry - inset)
        rim.shader = SweepGradient(
            cx, 0f,
            intArrayOf(towards(a, light), towards(b, light), towards(a, light), towards(b, light), towards(a, light)),
            null,
        ).apply { setLocalMatrix(Matrix().apply { setRotate(spin, cx, 0f) }) }
        rim.alpha = (fade * 0.85f).toInt()
        canvas.drawOval(edge, rim)

        // The label waits until the mouth is wide enough to hold it.
        if (label.isNotEmpty() && grow > 0.92f) {
            canvas.drawText(label, cx, ry * 0.5f, text)
        }
    }

    private fun withAlpha(color: Int, alpha: Int): Int =
        Color.argb(alpha.coerceIn(0, 255), Color.red(color), Color.green(color), Color.blue(color))

    /** Mixes `color` 55% of the way to `light`. */
    private fun towards(color: Int, light: Int): Int = Color.rgb(
        Color.red(color) + ((Color.red(light) - Color.red(color)) * 0.55f).toInt(),
        Color.green(color) + ((Color.green(light) - Color.green(color)) * 0.55f).toInt(),
        Color.blue(color) + ((Color.blue(light) - Color.blue(color)) * 0.55f).toInt(),
    )
}
