package dev.portal.app

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

val PortalViolet = Color(0xFF7C4DFF)
val PortalCyan = Color(0xFF4DE8FF)
val PortalVoid = Color(0xFF07040F)
val PortalSurface = Color(0xFF160E2C)

private val PortalColors = darkColorScheme(
    primary = PortalViolet,
    onPrimary = Color.White,
    secondary = PortalCyan,
    onSecondary = Color(0xFF00151A),
    tertiary = PortalCyan,
    background = PortalVoid,
    onBackground = Color(0xFFF1EDFF),
    surface = PortalSurface,
    onSurface = Color(0xFFF1EDFF),
    surfaceVariant = Color(0xFF221641),
    onSurfaceVariant = Color(0xFFA99BD6),
    surfaceContainerHigh = Color(0xFF1E1438),
    surfaceContainer = Color(0xFF1A1132),
    outline = Color(0x667C4DFF),
    error = Color(0xFFFF4D6D),
)

/** Deep-space colours and a soft violet glow behind every screen. */
@Composable
fun PortalTheme(content: @Composable BoxScope.() -> Unit) {
    MaterialTheme(colorScheme = PortalColors) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(PortalVoid)
                .background(
                    Brush.radialGradient(
                        colors = listOf(PortalViolet.copy(alpha = 0.22f), Color.Transparent),
                        center = Offset(900f, -120f),
                        radius = 1400f,
                    ),
                ),
        ) {
            // Light text on the dark portal background for everything inside.
            androidx.compose.runtime.CompositionLocalProvider(
                androidx.compose.material3.LocalContentColor provides PortalColors.onBackground,
            ) {
                Box(modifier = Modifier.fillMaxSize(), content = content)
            }
        }
    }
}

/**
 * The animated portal: a dark mouth, counter-rotating violet/cyan arcs, and
 * a breathing core. `busy` spins it faster while something goes through.
 */
@Composable
fun PortalRing(size: Dp, busy: Boolean = false, modifier: Modifier = Modifier) {
    val transition = rememberInfiniteTransition(label = "portal")
    val period = if (busy) 900 else 3200
    val spin by transition.animateFloat(
        initialValue = 0f,
        targetValue = 360f,
        animationSpec = infiniteRepeatable(tween(period, easing = LinearEasing)),
        label = "spin",
    )
    val breathe by transition.animateFloat(
        initialValue = 0.85f,
        targetValue = 1.15f,
        animationSpec = infiniteRepeatable(tween(1300), RepeatMode.Reverse),
        label = "breathe",
    )
    Canvas(modifier = modifier.size(size)) {
        val r = this.size.minDimension / 2f
        val c = center
        // Glow and mouth.
        drawCircle(
            Brush.radialGradient(
                listOf(PortalViolet.copy(alpha = 0.55f), Color.Transparent),
                center = c,
                radius = r,
            ),
            radius = r,
        )
        drawCircle(
            Brush.radialGradient(
                listOf(Color(0xFF05010D), Color(0xFF12052E), PortalViolet.copy(alpha = 0.9f)),
                center = c,
                radius = r * 0.78f,
            ),
            radius = r * 0.78f,
        )
        drawCircle(
            Brush.radialGradient(listOf(PortalCyan.copy(alpha = 0.35f), Color.Transparent), c, r * 0.3f * breathe),
            radius = r * 0.3f * breathe,
        )
        // Swirling arcs.
        val arcs = listOf(0.74f to 1f, 0.6f to -1.4f, 0.46f to 1.8f)
        arcs.forEachIndexed { i, (frac, speed) ->
            val rr = r * frac
            rotate(spin * speed, c) {
                drawArc(
                    brush = Brush.sweepGradient(listOf(Color.Transparent, PortalViolet, PortalCyan, Color.Transparent), c),
                    startAngle = 0f,
                    sweepAngle = 220f,
                    useCenter = false,
                    topLeft = Offset(c.x - rr, c.y - rr),
                    size = Size(rr * 2, rr * 2),
                    style = Stroke(width = r * (0.07f - i * 0.015f), cap = StrokeCap.Round),
                )
            }
        }
        drawCircle(PortalCyan.copy(alpha = 0.8f), radius = r * 0.78f, style = Stroke(width = r * 0.025f))
    }
}
