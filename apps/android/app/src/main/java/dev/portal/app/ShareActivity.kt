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
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.foundation.layout.Box
import androidx.compose.ui.Alignment
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.portal_uniffi.FfiPeerInfo

/**
 * Share-sheet entry point. This is Portal's required Android ingestion path;
 * the drag overlay is a best-effort extra (see docs/spikes/R1-android-drag.md).
 */
class ShareActivity : ComponentActivity() {
    private val items = mutableStateOf<List<SharedItem>>(emptyList())
    private val selected = mutableStateOf<String?>(null)
    private val status = mutableStateOf<String?>(null)
    private val sending = mutableStateOf(false)
    private val transferId = mutableStateOf<ULong?>(null)

    /** Set when the user picked a computer straight from the share sheet. */
    private var directPeer: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        items.value = ShareIntentParser.parse(intent, contentResolver)
        directPeer = DirectShare.peerFrom(intent)
        directPeer?.let { selected.value = it }
        PortalCore.startAsync(this)

        setContent {
            PortalTheme {
                val state by PortalCore.state.collectAsState()
                // Direct Share already named the device: send right away.
                if (directPeer != null && state.ready && state.peers.any { it.deviceIdHex == directPeer } &&
                    !sending.value && transferId.value == null && status.value == null && items.value.isNotEmpty()
                ) {
                    directPeer = null
                    send()
                }
                if (selected.value == null) {
                    selected.value = PortalCore.preferredPeer()?.deviceIdHex ?: state.peers.firstOrNull()?.deviceIdHex
                }
                Screen(state)
                state.requests.firstOrNull()?.let { RequestDialog(this@ShareActivity, it) }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        items.value = ShareIntentParser.parse(intent, contentResolver)
        status.value = null
        transferId.value = null
        directPeer = DirectShare.peerFrom(intent)
        directPeer?.let { selected.value = it }
    }

    @Composable
    private fun Screen(state: PortalState) {
        Column(
            modifier = Modifier.fillMaxSize().padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("Send with Portal", style = MaterialTheme.typography.headlineSmall)
            val transfer = transferId.value?.let { state.transfers[it] }
            val through = status.value == "Sent." || transfer?.state == "done"
            val inFlight = sending.value || (transfer != null && transfer.state != "done" && !transfer.state.startsWith("failed"))
            // Items shrink and fade into the portal once they are on their way.
            val suck by androidx.compose.animation.core.animateFloatAsState(
                targetValue = if (inFlight || through) 0f else 1f,
                animationSpec = androidx.compose.animation.core.tween(650),
                label = "suck",
            )
            Box(modifier = Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                PortalRing(size = 190.dp, busy = inFlight)
                if (through) {
                    Text("Through the portal", style = MaterialTheme.typography.titleMedium, color = PortalCyan)
                }
            }
            val list = items.value
            if (list.isEmpty()) {
                Text("Nothing Portal can send was shared.")
            } else {
                Text("${list.size} item(s)")
                LazyColumn(
                    modifier = Modifier
                        .weight(1f, fill = false)
                        .graphicsLayer {
                            scaleX = 0.4f + 0.6f * suck
                            scaleY = 0.4f + 0.6f * suck
                            alpha = suck
                            translationY = -260f * (1f - suck)
                            rotationZ = 25f * (1f - suck)
                        },
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(list) { item -> ItemRow(item) }
                }
            }
            HorizontalDivider()

            when {
                !state.ready -> Text("Portal core unavailable: ${state.error ?: "starting"}")
                state.peers.isEmpty() -> {
                    Text("No paired device yet. Open Portal and pair with your computer first.")
                    OutlinedButton(onClick = {
                        startActivity(Intent(this@ShareActivity, MainActivity::class.java))
                    }) { Text("Open Portal") }
                }
                else -> {
                    Text("Send to", style = MaterialTheme.typography.titleSmall)
                    state.peers.forEach { PeerChoice(it) }
                }
            }

            transferId.value?.let { id -> state.transfers[id] }?.let { t ->
                if (t.total > 0u) {
                    LinearProgressIndicator(
                        progress = { (t.done.toDouble() / t.total.toDouble()).toFloat() },
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                Text(
                    when {
                        t.state == "done" -> "Sent."
                        t.state.startsWith("failed") -> "Failed: ${t.state.removePrefix("failed: ")}"
                        else -> "Sending…"
                    },
                )
            }
            status.value?.let { Text(it) }

            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Button(
                    onClick = { send() },
                    enabled = state.ready && list.isNotEmpty() && selected.value != null && !sending.value,
                ) { Text("Send") }
                OutlinedButton(onClick = { finish() }) { Text("Close") }
            }
        }
    }

    @Composable
    private fun PeerChoice(peer: FfiPeerInfo) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .selectable(selected = selected.value == peer.deviceIdHex) { selected.value = peer.deviceIdHex },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RadioButton(selected = selected.value == peer.deviceIdHex, onClick = { selected.value = peer.deviceIdHex })
            Text(peer.name)
        }
    }

    private fun send() {
        val node = PortalCore.node() ?: return
        val peer = selected.value ?: return
        PortalCore.setPreferredPeer(peer)
        val list = items.value
        sending.value = true
        status.value = null
        lifecycleScope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching {
                    val files = list.filterIsInstance<SharedItem.Content>()
                    list.forEach { item ->
                        when (item) {
                            is SharedItem.Text -> node.sendText(peer, item.text)
                            is SharedItem.Link -> node.sendText(peer, item.url)
                            is SharedItem.Content -> {}
                        }
                    }
                    if (files.isNotEmpty()) {
                        node.sendItems(peer, files.map { ContentUriSource(contentResolver, it) })
                    } else {
                        null
                    }
                }
            }
            sending.value = false
            result.fold(
                onSuccess = { id ->
                    if (id != null) transferId.value = id else status.value = "Sent."
                },
                onFailure = { status.value = "Could not send: ${it.userMessage()}" },
            )
        }
    }

    @Composable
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
