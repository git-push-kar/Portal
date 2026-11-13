package dev.portal.app

import android.content.Context
import android.text.format.Formatter
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.unit.dp

/** Shared by every Portal screen so an incoming request is never missed. */
@Composable
fun RequestDialog(context: Context, request: RequestUi) {
    var always by remember(request.id) { mutableStateOf(false) }
    val risky = request.items.any { it.risky }
    AlertDialog(
        onDismissRequest = {},
        icon = { PortalRing(size = 64.dp, busy = true) },
        title = { Text("${request.from} wants to send ${request.items.size} file${if (request.items.size == 1) "" else "s"}") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    Formatter.formatShortFileSize(context, request.total.toLong()) + " through the portal",
                    color = PortalMuted,
                )
                request.items.take(5).forEach {
                    Text(
                        (if (it.risky) "⚠ " else "") + it.name,
                        style = MaterialTheme.typography.bodyMedium,
                        color = if (it.risky) PortalDanger else MaterialTheme.colorScheme.onSurface,
                        maxLines = 1,
                        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                    )
                }
                if (request.items.size > 5) {
                    Text("…and ${request.items.size - 5} more", style = MaterialTheme.typography.bodySmall, color = PortalMuted)
                }
                if (risky) {
                    Text(
                        "Contains a potentially unsafe file. Portal never opens files for you.",
                        style = MaterialTheme.typography.bodySmall,
                        color = PortalDanger,
                    )
                } else {
                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                        Text(
                            "Always allow from ${request.from}",
                            modifier = androidx.compose.ui.Modifier.weight(1f),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        androidx.compose.material3.Switch(checked = always, onCheckedChange = { always = it })
                    }
                }
            }
        },
        confirmButton = {
            Button(onClick = { PortalCore.respond(context, request.id, accept = true, always = always) }) { Text("Allow") }
        },
        dismissButton = {
            TextButton(onClick = { PortalCore.respond(context, request.id, accept = false, always = false) }) { Text("Deny", color = PortalMuted) }
        },
    )
}
