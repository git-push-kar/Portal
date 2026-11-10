package dev.portal.app

import android.content.Intent
import android.os.Bundle
import android.text.format.Formatter
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/**
 * Share-sheet entry point. This is Portal's required Android ingestion path;
 * the drag overlay is a best-effort extra (see docs/spikes/R1-android-drag.md).
 */
class ShareActivity : ComponentActivity() {
    private val items = mutableStateOf<List<SharedItem>>(emptyList())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        items.value = ShareIntentParser.parse(intent, contentResolver)
        val device = PortalCore.device(this)

        setContent {
            MaterialTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    Column(
                        modifier = Modifier.fillMaxSize().padding(24.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Text("Send with Portal", style = MaterialTheme.typography.headlineSmall)
                        val list = items.value
                        if (list.isEmpty()) {
                            Text("Nothing Portal can send was shared.")
                        } else {
                            Text("${list.size} item(s)")
                            LazyColumn(
                                modifier = Modifier.weight(1f, fill = false),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                items(list) { item -> ItemRow(item) }
                            }
                        }
                        HorizontalDivider()
                        device.fold(
                            onSuccess = { Text("This device: ${it.fingerprint()}") },
                            onFailure = { Text("Portal core unavailable: ${it.message}") },
                        )
                        Text(
                            "No paired device yet. Pairing UI and the transfer engine are " +
                                "still in progress, so nothing is sent.",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Button(onClick = {}, enabled = false) { Text("Send") }
                            OutlinedButton(onClick = { finish() }) { Text("Cancel") }
                        }
                    }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        items.value = ShareIntentParser.parse(intent, contentResolver)
    }

    @androidx.compose.runtime.Composable
    private fun ItemRow(item: SharedItem) {
        Column(modifier = Modifier.fillMaxWidth()) {
            when (item) {
                is SharedItem.Content -> {
                    Text(item.displayName, style = MaterialTheme.typography.bodyLarge)
                    val size = item.sizeBytes?.let { Formatter.formatShortFileSize(this@ShareActivity, it) }
                    Text(
                        listOfNotNull(item.mimeType, size).joinToString(" · ").ifEmpty { "unknown type" },
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                is SharedItem.Link -> {
                    Text("Link", style = MaterialTheme.typography.bodyLarge)
                    Text(item.url, style = MaterialTheme.typography.bodySmall, maxLines = 2)
                }
                is SharedItem.Text -> {
                    Text(item.subject ?: "Text", style = MaterialTheme.typography.bodyLarge)
                    Text(item.text, style = MaterialTheme.typography.bodySmall, maxLines = 3)
                }
            }
        }
    }
}
