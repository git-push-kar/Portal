package dev.portal.app

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin
import kotlinx.coroutines.delay

val PortalViolet = Color(0xFF8B7CFF)
val PortalCyan = Color(0xFF5CE1FF)
val PortalPink = Color(0xFFF08CFF)
val PortalVoid = Color(0xFF0A0A0F)
val PortalSurface = Color(0xFF121219)
val PortalRaised = Color(0xFF191922)
val PortalLine = Color(0x12FFFFFF)
val PortalMuted = Color(0xFF9797A8)
val PortalOk = Color(0xFF4ADE9B)
val PortalDanger = Color(0xFFFF6B81)

private val PortalColors = darkColorScheme(
    primary = PortalViolet,
    onPrimary = Color(0xFF0E0B24),
    primaryContainer = Color(0xFF2A2456),
    onPrimaryContainer = Color(0xFFE4E0FF),
    secondary = PortalCyan,
    onSecondary = Color(0xFF00151A),
    secondaryContainer = Color(0xFF23233A),
    onSecondaryContainer = Color(0xFFEDEDF3),
    tertiary = PortalCyan,
    background = PortalVoid,
    onBackground = Color(0xFFEDEDF3),
    surface = PortalSurface,
    onSurface = Color(0xFFEDEDF3),
    surfaceVariant = Color(0xFF22222D),
    onSurfaceVariant = PortalMuted,
    surfaceContainerLowest = PortalVoid,
    surfaceContainerLow = PortalSurface,
    surfaceContainer = PortalSurface,
    surfaceContainerHigh = PortalRaised,
    surfaceContainerHighest = Color(0xFF22222D),
    outline = Color(0x33FFFFFF),
    outlineVariant = Color(0x1AFFFFFF),
    error = PortalDanger,
    onError = Color(0xFF2A0610),
)

private val PortalShapes = Shapes(
    extraSmall = RoundedCornerShape(8.dp),
    small = RoundedCornerShape(12.dp),
    medium = RoundedCornerShape(16.dp),
    large = RoundedCornerShape(22.dp),
    extraLarge = RoundedCornerShape(28.dp),
)

private val PortalType = Typography().run {
    copy(
        displaySmall = displaySmall.copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.02).em),
        headlineMedium = headlineMedium.copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.02).em),
        headlineSmall = headlineSmall.copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.02).em),
        titleLarge = titleLarge.copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.015).em),
        titleMedium = titleMedium.copy(fontWeight = FontWeight.SemiBold, letterSpacing = (-0.005).em),
        labelLarge = labelLarge.copy(fontWeight = FontWeight.SemiBold),
    )
}

/**
 * Quiet graphite surfaces with one soft wash of colour at the top. Content
 * is kept clear of the status bar, navigation bar, and keyboard.
 */
@Composable
fun PortalTheme(content: @Composable BoxScope.() -> Unit) {
    MaterialTheme(colorScheme = PortalColors, shapes = PortalShapes, typography = PortalType) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(PortalVoid)
                .background(
                    Brush.radialGradient(
                        colors = listOf(PortalViolet.copy(alpha = 0.18f), Color.Transparent),
                        center = Offset(760f, -160f),
                        radius = 1300f,
                    ),
                ),
        ) {
            CompositionLocalProvider(LocalContentColor provides PortalColors.onBackground) {
                Box(modifier = Modifier.fillMaxSize().safeDrawingPadding(), content = content)
            }
        }
    }
}

/**
 * The portal: a dark lens with colour drifting around the inside of its rim,
 * held by a hairline of light. `busy` speeds the drift up and runs a comet
 * around the edge while something goes through.
 */
@Composable
fun PortalRing(size: Dp, busy: Boolean = false, modifier: Modifier = Modifier) {
    // Degrees per second; eased so the portal never jumps between speeds.
    val speed by animateFloatAsState(if (busy) 150f else 34f, tween(700), label = "speed")
    val comet by animateFloatAsState(if (busy) 1f else 0f, tween(350), label = "comet")
    var angle by remember { mutableFloatStateOf(0f) }
    var seconds by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(Unit) {
        var last = withFrameNanos { it }
        while (true) {
            val now = withFrameNanos { it }
            val dt = (now - last) / 1e9f
            last = now
            angle = (angle + speed * dt) % 360f
            seconds = (seconds + dt) % 5f
        }
    }
    Canvas(modifier = modifier.size(size)) {
        val half = this.size.minDimension / 2f
        val c = center
        val r = half * 0.8f
        val breathe = 0.5f + 0.5f * sin(seconds * 2f * PI.toFloat() / 5f)

        // Halo outside the lens.
        drawCircle(
            Brush.radialGradient(
                0.55f to PortalViolet.copy(alpha = 0.30f + 0.10f * breathe),
                0.8f to PortalCyan.copy(alpha = 0.07f),
                1f to Color.Transparent,
                center = c,
                radius = half,
            ),
            radius = half,
        )

        // Lens: three soft lights orbiting behind a dark centre.
        val lens = Path().apply { addOval(androidx.compose.ui.geometry.Rect(c, r)) }
        clipPath(lens) {
            drawCircle(Color(0xFF06060B), radius = r, center = c)
            val lights = listOf(PortalViolet to 0f, PortalCyan to 125f, PortalPink to 235f)
            for ((color, offset) in lights) {
                val a = (angle + offset) * PI.toFloat() / 180f
                val at = Offset(c.x + cos(a) * r * 0.78f, c.y + sin(a) * r * 0.78f)
                drawCircle(
                    Brush.radialGradient(
                        listOf(color.copy(alpha = 0.95f), color.copy(alpha = 0.35f), Color.Transparent),
                        center = at,
                        radius = r * 0.95f,
                    ),
                    radius = r * 0.95f,
                    center = at,
                )
            }
            drawCircle(
                Brush.radialGradient(
                    0f to Color(0xFF05050A),
                    0.38f to Color(0xFF05050A),
                    0.56f to Color(0xD905050A),
                    0.82f to Color(0x4005050A),
                    1f to Color.Transparent,
                    center = c,
                    radius = r,
                ),
                radius = r,
                center = c,
            )
        }

        // Hairline.
        val hair = (1.dp.toPx()).coerceAtLeast(half * 0.012f)
        drawCircle(Color.White.copy(alpha = 0.3f), radius = r - hair / 2f, center = c, style = Stroke(hair))

        // Comet around the rim while busy.
        if (comet > 0.01f) {
            rotate(angle * 2f, c) {
                drawArc(
                    brush = Brush.sweepGradient(
                        0f to Color.Transparent,
                        0.3f to Color.White.copy(alpha = comet),
                        0.301f to Color.Transparent,
                        1f to Color.Transparent,
                        center = c,
                    ),
                    startAngle = 0f,
                    sweepAngle = 108f,
                    useCenter = false,
                    topLeft = Offset(c.x - r, c.y - r),
                    size = Size(r * 2, r * 2),
                    style = Stroke(width = hair * 2.2f, cap = StrokeCap.Round),
                )
            }
        }
    }
}

/** A flat card with a hairline border: the app's one container. */
@Composable
fun PortalCard(
    modifier: Modifier = Modifier,
    title: String? = null,
    raised: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.large,
        color = if (raised) PortalRaised else PortalSurface,
        border = BorderStroke(1.dp, PortalLine),
    ) {
        Column(modifier = Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (title != null) Text(title, style = MaterialTheme.typography.titleMedium)
            content()
        }
    }
}

/**
 * Springs the element in (fade, rise, slight scale) the first time it is
 * shown. `index` staggers siblings.
 */
fun Modifier.springIn(index: Int = 0): Modifier = composed {
    val progress = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        delay(index.coerceIn(0, 8) * 45L)
        progress.animateTo(1f, spring(dampingRatio = 0.72f, stiffness = Spring.StiffnessMediumLow))
    }
    graphicsLayer {
        val p = progress.value
        alpha = p.coerceIn(0f, 1f)
        translationY = (1f - p) * 14.dp.toPx()
        val s = 0.97f + 0.03f * p
        scaleX = s
        scaleY = s
    }
}
