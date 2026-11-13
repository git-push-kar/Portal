package dev.portal.app

import android.content.Intent
import android.graphics.Color as AndroidColor
import android.os.Bundle
import android.text.format.Formatter
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Surface
import androidx.compose.material3.TextButton
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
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
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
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
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
        )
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
            modifier = Modifier.fillMaxSize().padding(horizontal = 20.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("Send with Portal", style = MaterialTheme.typography.headlineSmall)
            val transfer = transferId.value?.let { state.transfers[it] }
            val failed = transfer?.state?.startsWith("failed") == true || status.value?.startsWith("Could not") == true
            val through = status.value == "Sent." || transfer?.state == "done"
            val inFlight = sending.value || (transfer != null && transfer.state != "done" && !failed)
            // Items fall into the portal once they are on their way.
            val suck by animateFloatAsState(
                targetValue = if (inFlight || through) 0f else 1f,
                animationSpec = if (inFlight || through) tween(520) else spring(dampingRatio = 0.7f, stiffness = Spring.StiffnessMediumLow),
                label = "suck",
            )
            // The portal swells a little as things arrive in it.
            val swell by animateFloatAsState(
                targetValue = if (through) 1.08f else if (inFlight) 1.03f else 1f,
                animationSpec = spring(dampingRatio = 0.45f, stiffness = Spring.StiffnessMediumLow),
                label = "swell",
            )
            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                PortalRing(
                    size = 176.dp,
                    busy = inFlight,
                    modifier = Modifier.graphicsLayer {
                        scaleX = swell
                        scaleY = swell
                    },
                )
                AnimatedContent(
                    targetState = when {
                        through -> "Through the portal"
                        failed -> "Did not go through"
                        inFlight -> "Sending…"
                        else -> ""
                    },
                    transitionSpec = { (fadeIn() + scaleIn(initialScale = 0.9f)) togetherWith fadeOut() },
                    label = "headline",
                ) { headline ->
                    Text(
                        headline,
                        style = MaterialTheme.typography.titleMedium,
                        color = when (headline) {
                            "Through the portal" -> PortalOk
                            "Did not go through" -> PortalDanger
                            else -> PortalMuted
                        },
                    )
                }
            }
            val list = items.value
            if (list.isEmpty()) {
                Text("Nothing Portal can send was shared.", color = PortalMuted)
            } else {
                PortalCard(
                    modifier = Modifier
                        .weight(1f, fill = false)
                        .graphicsLayer {
                            val s = 0.55f + 0.45f * suck
                            scaleX = s
                            scaleY = s
                            alpha = suck
                            translationY = -180.dp.toPx() * (1f - suck)
                            transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0.5f, 0f)
                        },
                ) {
                    Text(
                        if (list.size == 1) "1 item" else "${list.size} items",
                        style = MaterialTheme.typography.labelLarge,
                        color = PortalMuted,
                    )
                    LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        items(list) { item -> ItemRow(item) }
                    }
                }
            }

            when {
                !state.ready -> Text("Portal core unavailable: ${state.error ?: "starting"}", color = PortalMuted)
                state.peers.isEmpty() -> {
                    Text("No paired device yet. Open Portal and pair with your computer first.", color = PortalMuted)
                    OutlinedButton(onClick = {
                        startActivity(Intent(this@ShareActivity, MainActivity::class.java))
                    }) { Text("Open Portal") }
                }
                else -> {
                    Text("Send to", style = MaterialTheme.typography.labelLarge, color = PortalMuted)
                    state.peers.forEach { PeerChoice(it) }
                }
            }

            transfer?.let { t ->
                if (t.total > 0u) {
                    val progress by animateFloatAsState(
                        (t.done.toDouble() / t.total.toDouble()).toFloat().coerceIn(0f, 1f),
                        spring(stiffness = Spring.StiffnessLow),
                        label = "progress",
                    )
                    LinearProgressIndicator(
                        progress = { progress },
                        modifier = Modifier.fillMaxWidth().height(4.dp),
                        color = if (failed) PortalDanger else PortalAccent,
                        trackColor = Color(0x14FFFFFF),
                        strokeCap = StrokeCap.Round,
                        gapSize = 0.dp,
                        drawStopIndicator = {},
                    )
                }
                Text(
                    when {
                        t.state == "done" -> "Sent."
                        t.state.startsWith("failed") -> "Failed: ${t.state.removePrefix("failed: ")}"
                        else -> "Sending…"
                    },
                    color = if (failed) PortalDanger else PortalMuted,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            status.value?.let {
                Text(it, color = if (failed) PortalDanger else PortalMuted, style = MaterialTheme.typography.bodyMedium)
            }

            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Button(
                    onClick = { send() },
                    enabled = state.ready && list.isNotEmpty() && selected.value != null && !sending.value,
                    modifier = Modifier.weight(1f).height(52.dp),
                    shape = MaterialTheme.shapes.medium,
                ) { Text("Send") }
                TextButton(onClick = { finish() }, modifier = Modifier.height(52.dp)) { Text("Close", color = PortalMuted) }
            }
        }
    }

    @Composable
    private fun PeerChoice(peer: FfiPeerInfo) {
        val chosen = selected.value == peer.deviceIdHex
        val border by animateColorAsState(if (chosen) PortalAccent else PortalLine, label = "border")
        val fill by animateColorAsState(if (chosen) PortalAccent.copy(alpha = 0.12f) else PortalSurface, label = "fill")
        val dot by animateFloatAsState(
            if (chosen) 1f else 0f,
            spring(dampingRatio = 0.5f, stiffness = Spring.StiffnessMedium),
            label = "dot",
        )
        Surface(
            modifier = Modifier
                .fillMaxWidth()
                .clip(MaterialTheme.shapes.medium)
                .selectable(selected = chosen, role = Role.RadioButton) { selected.value = peer.deviceIdHex },
            shape = MaterialTheme.shapes.medium,
            color = fill,
            border = BorderStroke(1.dp, border),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(peer.name, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                Box(
                    modifier = Modifier
                        .size(10.dp)
                        .graphicsLayer {
                            scaleX = dot
                            scaleY = dot
                        }
                        .clip(CircleShape)
                        .background(PortalAccent),
                )
            }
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
                    Text(item.displayName, style = MaterialTheme.typography.bodyLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    val size = item.sizeBytes?.let { Formatter.formatShortFileSize(this@ShareActivity, it) }
                    Text(
                        listOfNotNull(item.mimeType, size).joinToString(" · ").ifEmpty { "unknown type" },
                        style = MaterialTheme.typography.bodySmall,
                        color = PortalMuted,
                    )
                }
                is SharedItem.Link -> {
                    Text("Link", style = MaterialTheme.typography.bodyLarge)
                    Text(item.url, style = MaterialTheme.typography.bodySmall, color = PortalAccent2, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                is SharedItem.Text -> {
                    Text(item.subject ?: "Text", style = MaterialTheme.typography.bodyLarge)
                    Text(item.text, style = MaterialTheme.typography.bodySmall, color = PortalMuted, maxLines = 3, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}
