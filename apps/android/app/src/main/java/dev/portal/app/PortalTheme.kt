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
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin
import kotlinx.coroutines.delay

/** The chosen theme's two rim colours (see [Appearance]). */
val PortalAccent: Color get() = Appearance.palette.a
val PortalAccent2: Color get() = Appearance.palette.b
val PortalVoid = Color(0xFF0B0C11)
val PortalSurface = Color(0xFF111319)
val PortalRaised = Color(0xFF171A22)
val PortalLine = Color(0x12D6E0FF)
val PortalMuted = Color(0xFF969BAB)
val PortalOk = Color(0xFF6DD3A6)
val PortalDanger: Color get() = Appearance.palette.danger

private val PortalText = Color(0xFFE9EBF2)

private fun portalColors(p: PortalPalette) = darkColorScheme(
    primary = p.primary,
    onPrimary = p.onPrimary,
    primaryContainer = lerp(p.a, PortalVoid, 0.72f),
    onPrimaryContainer = lerp(p.a, Color.White, 0.75f),
    secondary = p.b,
    onSecondary = PortalVoid,
    secondaryContainer = Color(0xFF1F2330),
    onSecondaryContainer = PortalText,
    tertiary = p.b,
    background = PortalVoid,
    onBackground = PortalText,
    surface = PortalSurface,
    onSurface = PortalText,
    surfaceVariant = Color(0xFF1F2330),
    onSurfaceVariant = PortalMuted,
    surfaceContainerLowest = PortalVoid,
    surfaceContainerLow = PortalSurface,
    surfaceContainer = PortalSurface,
    surfaceContainerHigh = PortalRaised,
    surfaceContainerHighest = Color(0xFF1F2330),
    outline = Color(0x33D6E0FF),
    outlineVariant = Color(0x1AD6E0FF),
    error = p.danger,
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
 * Ink surfaces with one soft wash of the theme's colour at the top. Content
 * is kept clear of the status bar, navigation bar, and keyboard.
 */
@Composable
fun PortalTheme(content: @Composable BoxScope.() -> Unit) {
    val context = LocalContext.current
    remember { Appearance.init(context) }
    val palette = Appearance.palette
    val colors = remember(palette) { portalColors(palette) }
    MaterialTheme(colorScheme = colors, shapes = PortalShapes, typography = PortalType) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(PortalVoid)
                .background(
                    Brush.radialGradient(
                        colors = listOf(palette.a.copy(alpha = 0.11f), Color.Transparent),
                        center = Offset(760f, -160f),
                        radius = 1300f,
                    ),
                ),
        ) {
            CompositionLocalProvider(LocalContentColor provides colors.onBackground) {
                Box(modifier = Modifier.fillMaxSize().safeDrawingPadding(), content = content)
            }
        }
    }
}

/**
 * The portal: a dark lens with the theme's colours drifting slowly round the
 * inside of its rim, held by a hairline of light. `busy` speeds the drift up
 * and runs a soft arc of light round the edge while something goes through.
 */
@Composable
fun PortalRing(size: Dp, busy: Boolean = false, modifier: Modifier = Modifier) {
    val palette = Appearance.palette
    // Degrees per second; eased so the portal never jumps between speeds.
    val speed by animateFloatAsState(if (busy) 52f else 16f, tween(900), label = "speed")
    val arc by animateFloatAsState(if (busy) 1f else 0f, tween(500), label = "arc")
    var angle by remember { mutableFloatStateOf(0f) }
    var seconds by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(Unit) {
        var last = withFrameNanos { it }
        while (true) {
            val now = withFrameNanos { it }
            val dt = (now - last) / 1e9f
            last = now
            angle = (angle + speed * dt) % 360f
            seconds = (seconds + dt) % 7f
        }
    }
    Canvas(modifier = modifier.size(size)) {
        val half = this.size.minDimension / 2f
        val c = center
        val r = half * 0.8f
        val breathe = 0.5f + 0.5f * sin(seconds * 2f * PI.toFloat() / 7f)

        // Faint halo outside the lens.
        drawCircle(
            Brush.radialGradient(
                0.55f to palette.a.copy(alpha = 0.2f + 0.06f * breathe),
                0.8f to palette.b.copy(alpha = 0.05f),
                1f to Color.Transparent,
                center = c,
                radius = half,
            ),
            radius = half,
        )

        // Lens: three soft lights orbiting behind a dark centre.
        val lens = Path().apply { addOval(androidx.compose.ui.geometry.Rect(c, r)) }
        clipPath(lens) {
            drawCircle(palette.core, radius = r, center = c)
            val lights = listOf(palette.a to 0f, palette.b to 125f, palette.third to 235f)
            for ((color, offset) in lights) {
                val a = (angle + offset) * PI.toFloat() / 180f
                val at = Offset(c.x + cos(a) * r * 0.8f, c.y + sin(a) * r * 0.8f)
                drawCircle(
                    Brush.radialGradient(
                        listOf(color.copy(alpha = 0.8f), color.copy(alpha = 0.25f), Color.Transparent),
                        center = at,
                        radius = r * 0.9f,
                    ),
                    radius = r * 0.9f,
                    center = at,
                )
            }
            drawCircle(
                Brush.radialGradient(
                    0f to palette.core,
                    0.42f to palette.core,
                    0.6f to palette.core.copy(alpha = 0.88f),
                    0.84f to palette.core.copy(alpha = 0.3f),
                    1f to Color.Transparent,
                    center = c,
                    radius = r,
                ),
                radius = r,
                center = c,
            )
        }

        // Hairline, brightest at the top.
        val hair = (1.dp.toPx()).coerceAtLeast(half * 0.012f)
        drawCircle(
            Brush.verticalGradient(
                listOf(palette.glint.copy(alpha = 0.45f), Color.White.copy(alpha = 0.1f)),
                startY = c.y - r,
                endY = c.y + r,
            ),
            radius = r - hair / 2f,
            center = c,
            style = Stroke(hair),
        )

        // Soft arc of light round the rim while busy.
        if (arc > 0.01f) {
            rotate(angle * 3f, c) {
                drawArc(
                    brush = Brush.sweepGradient(
                        0f to Color.Transparent,
                        0.22f to palette.b.copy(alpha = 0.35f * arc),
                        0.3f to palette.glint.copy(alpha = 0.9f * arc),
                        0.301f to Color.Transparent,
                        1f to Color.Transparent,
                        center = c,
                    ),
                    startAngle = 0f,
                    sweepAngle = 108f,
                    useCenter = false,
                    topLeft = Offset(c.x - r, c.y - r),
                    size = Size(r * 2, r * 2),
                    style = Stroke(width = hair * 1.8f, cap = StrokeCap.Round),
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
        progress.animateTo(1f, spring(dampingRatio = 0.9f, stiffness = Spring.StiffnessMediumLow))
    }
    graphicsLayer {
        val p = progress.value
        alpha = p.coerceIn(0f, 1f)
        translationY = (1f - p) * 8.dp.toPx()
        val s = 0.985f + 0.015f * p
        scaleX = s
        scaleY = s
    }
}
