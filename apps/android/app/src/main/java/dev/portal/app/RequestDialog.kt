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
                Text(Formatter.formatShortFileSize(context, request.total.toLong()) + " through the portal")
                request.items.take(5).forEach {
                    Text((if (it.risky) "⚠ " else "") + it.name, style = MaterialTheme.typography.bodySmall, maxLines = 1)
                }
                if (request.items.size > 5) Text("…and ${request.items.size - 5} more", style = MaterialTheme.typography.bodySmall)
                if (risky) {
                    Text("Contains a potentially unsafe file. Portal never opens files for you.", style = MaterialTheme.typography.bodySmall)
                } else {
                    Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                        androidx.compose.material3.Checkbox(checked = always, onCheckedChange = { always = it })
                        Text("Always allow from ${request.from}")
                    }
                }
            }
        },
        confirmButton = {
            Button(onClick = { PortalCore.respond(context, request.id, accept = true, always = always) }) { Text("Allow") }
        },
        dismissButton = {
            TextButton(onClick = { PortalCore.respond(context, request.id, accept = false, always = false) }) { Text("Deny") }
        },
    )
}
