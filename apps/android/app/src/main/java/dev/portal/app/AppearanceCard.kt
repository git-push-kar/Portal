package dev.portal.app

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * Colour theme and drag gate shape. Folded away until tapped; a change
 * applies at once to every screen and to the gate.
 */
@Composable
fun AppearanceCard(canPreview: Boolean, onPreview: () -> Unit, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    var expanded by remember { mutableStateOf(false) }
    val palette = Appearance.palette
    val shape = Appearance.shape
    PortalCard(modifier = modifier) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(MaterialTheme.shapes.small)
                .clickable { expanded = !expanded },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text("Appearance", style = MaterialTheme.typography.titleMedium)
                Text(
                    "${palette.name} · ${shape.title}",
                    style = MaterialTheme.typography.bodySmall,
                    color = PortalMuted,
                )
            }
            Text(if (expanded) "Hide" else "Show", color = PortalMuted, style = MaterialTheme.typography.labelLarge)
        }
        AnimatedVisibility(
            visible = expanded,
            enter = expandVertically(spring(dampingRatio = 0.9f, stiffness = Spring.StiffnessMediumLow)) + fadeIn(),
            exit = shrinkVertically() + fadeOut(),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Colour", style = MaterialTheme.typography.labelLarge, color = PortalMuted)
                Appearance.palettes.chunked(3).forEach { row ->
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        row.forEach { p ->
                            Swatch(p, selected = p.id == palette.id, modifier = Modifier.weight(1f)) {
                                Appearance.choose(context, p)
                            }
                        }
                    }
                }
                Text(
                    "Drag gate",
                    style = MaterialTheme.typography.labelLarge,
                    color = PortalMuted,
                    modifier = Modifier.padding(top = 6.dp),
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    GateShape.values().forEach { s ->
                        ShapeOption(s, palette, selected = s == shape, modifier = Modifier.weight(1f)) {
                            Appearance.choose(context, s)
                        }
                    }
                }
                if (canPreview) {
                    FilledTonalButton(
                        onClick = onPreview,
                        shape = MaterialTheme.shapes.medium,
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text("Preview at the top of the screen") }
                } else {
                    Text(
                        "Turn on the portal gate to preview it at the top of the screen.",
                        style = MaterialTheme.typography.bodySmall,
                        color = PortalMuted,
                    )
                }
            }
        }
    }
}

/** Border and fill shared by the theme and shape choices. */
@Composable
private fun Modifier.choice(selected: Boolean, accent: Color, onClick: () -> Unit): Modifier {
    val border by animateColorAsState(if (selected) accent.copy(alpha = 0.6f) else PortalLine, label = "choice")
    val fill by animateColorAsState(if (selected) accent.copy(alpha = 0.08f) else PortalVoid, label = "fill")
    val shape = MaterialTheme.shapes.medium
    return this
        .clip(shape)
        .background(fill)
        .border(1.dp, border, shape)
        .selectable(selected = selected, role = Role.RadioButton, onClick = onClick)
}

@Composable
private fun Swatch(p: PortalPalette, selected: Boolean, modifier: Modifier, onClick: () -> Unit) {
    Column(
        modifier = modifier.choice(selected, p.a, onClick).padding(vertical = 12.dp, horizontal = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Lens(p, Modifier.size(34.dp))
        Text(p.name, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A still, small portal in the palette's colours. */
@Composable
private fun Lens(p: PortalPalette, modifier: Modifier) {
    Canvas(modifier) {
        val r = size.minDimension / 2f
        drawCircle(p.core, r)
        drawCircle(
            Brush.sweepGradient(listOf(p.a, p.b, p.shadow, p.third, p.a, p.shadow, p.a), center),
            r,
            alpha = 0.9f,
        )
        drawCircle(
            Brush.radialGradient(
                0f to p.core,
                0.42f to p.core,
                0.66f to p.core.copy(alpha = 0.8f),
                1f to Color.Transparent,
                center = center,
                radius = r,
            ),
            r,
        )
        val hair = 1.dp.toPx()
        drawCircle(p.glint.copy(alpha = 0.35f), r - hair / 2f, style = Stroke(hair))
    }
}

/** A tiny screen with the gate hanging from its top edge, and its name. */
@Composable
private fun ShapeOption(s: GateShape, p: PortalPalette, selected: Boolean, modifier: Modifier, onClick: () -> Unit) {
    Column(
        modifier = modifier.choice(selected, p.a, onClick).padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(56.dp)
                .clip(RoundedCornerShape(8.dp))
                .background(Color(0xFF161922)),
        ) {
            val (rx, ry, cx) = when (s) {
                GateShape.Portal -> Triple(size.height * 0.42f, size.height * 0.42f, size.width * 0.38f)
                GateShape.Horizon -> Triple(size.width / 2f, size.height * 0.5f, size.width / 2f)
            }
            val oval = { inset: Float ->
                Pair(Offset(cx - rx + inset, -ry + inset), Size((rx - inset) * 2f, (ry - inset) * 2f))
            }
            val glow = 6.dp.toPx()
            oval(-glow).let { (o, sz) -> drawOval(p.a.copy(alpha = 0.12f), o, sz) }
            oval(0f).let { (o, sz) -> drawOval(Brush.horizontalGradient(listOf(p.a, p.b)), o, sz) }
            oval(2.dp.toPx()).let { (o, sz) ->
                drawOval(
                    Brush.radialGradient(
                        0f to p.core,
                        0.7f to p.core,
                        1f to p.core.copy(alpha = 0.6f),
                        center = Offset(cx, 0f),
                        radius = maxOf(rx, ry),
                    ),
                    o,
                    sz,
                )
            }
            drawLine(Color.White.copy(alpha = 0.12f), Offset(0f, 0.5f), Offset(size.width, 0.5f), 1f)
        }
        Column {
            Text(s.title, style = MaterialTheme.typography.titleSmall)
            Text(s.note, style = MaterialTheme.typography.bodySmall, color = PortalMuted)
        }
    }
}
