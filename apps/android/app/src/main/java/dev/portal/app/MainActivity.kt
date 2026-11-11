package dev.portal.app

import android.Manifest
import android.content.ClipData
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.text.format.Formatter
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning

class MainActivity : ComponentActivity() {
    private val pasted = mutableStateOf("")

    /** System picker: grants Portal read access to exactly what the user picks. */
    private val pickFiles = registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isEmpty()) return@registerForActivityResult
        val send = Intent(this, ShareActivity::class.java).apply {
            action = Intent.ACTION_SEND_MULTIPLE
            type = "*/*"
            putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        startActivity(send)
    }

    private val gateEnabled = mutableStateOf(false)
    private val notificationsOn = mutableStateOf(true)

    private val notificationPermission =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { PortalService.start(this) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Starting the node unwraps keys and binds a socket: keep it off the UI thread.
        PortalCore.startAsync(this)
        readPairLink(intent)
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            PortalService.start(this)
        }
        setContent {
            PortalTheme {
                val state by PortalCore.state.collectAsState()
                Home(state)
                PairingDialog(state.pairing)
                state.requests.firstOrNull()?.let { RequestDialog(this@MainActivity, it) }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        gateEnabled.value = Settings.canDrawOverlays(this)
        notificationsOn.value = Notifications.enabled(this)
        // Re-attach the gate if the overlay permission was just granted.
        if (gateEnabled.value) PortalService.start(this)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        readPairLink(intent)
    }

    /** Pre-fills the code from a portal://pair link; never pairs on its own. */
    private fun readPairLink(intent: Intent?) {
        val data = intent?.data ?: return
        if (intent.action == Intent.ACTION_VIEW && data.scheme == "portal" && data.host == "pair") {
            pasted.value = data.toString()
        }
    }

    private fun scan() {
        val options = GmsBarcodeScannerOptions.Builder()
            .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
            .build()
        GmsBarcodeScanning.getClient(this, options).startScan()
            .addOnSuccessListener { code -> code.rawValue?.let(PortalCore::beginPairing) }
    }

    @Composable
    private fun Home(state: PortalState) {
        var code by pasted
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                PortalRing(size = 56.dp, busy = state.transfers.values.any { it.state == "in progress" })
                Text("  Portal", style = MaterialTheme.typography.headlineMedium)
            }
            if (!state.ready) {
                Text("Portal could not start: ${state.error ?: "starting…"}")
                return@Column
            }
            Text(
                "${state.deviceName} · ${state.fingerprint}",
                style = MaterialTheme.typography.bodySmall,
                fontFamily = FontFamily.Monospace,
            )

            Section("Pair with a computer") {
                Text("Open Portal on your computer, choose “Pair a phone”, and scan the code.")
                Button(onClick = { scan() }) { Text("Scan pairing code") }
                OutlinedTextField(
                    value = code,
                    onValueChange = { code = it },
                    label = { Text("…or paste the code") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth().semantics { contentDescription = "pairing code input" },
                )
                OutlinedButton(enabled = code.isNotBlank(), onClick = {
                    PortalCore.beginPairing(code)
                    code = ""
                }) { Text("Pair") }
            }

            Section("Paired devices") {
                if (state.peers.isEmpty()) Text("None yet.")
                state.peers.forEach { peer ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(peer.name)
                            Text(peer.fingerprint, style = MaterialTheme.typography.bodySmall, fontFamily = FontFamily.Monospace)
                            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                                androidx.compose.material3.Switch(
                                    checked = peer.autoAccept,
                                    onCheckedChange = { PortalCore.setAutoAccept(peer, it) },
                                )
                                Text("  Always allow files", style = MaterialTheme.typography.bodySmall)
                            }
                        }
                        TextButton(onClick = { PortalCore.forget(peer) }) { Text("Forget") }
                    }
                }
                if (state.peers.isNotEmpty()) {
                    Button(onClick = { pickFiles.launch(arrayOf("*/*")) }) { Text("Send files…") }
                    Text(
                        "Or use Share → “Send with Portal” from any app.",
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }

            if (!notificationsOn.value) {
                Section("Notifications are off") {
                    Text("Text, links, and file requests from your computer appear as notifications. Turn them on so you see them.")
                    Button(onClick = {
                        startActivity(
                            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                                .putExtra(Settings.EXTRA_APP_PACKAGE, packageName),
                        )
                    }) { Text("Turn on notifications") }
                }
            }

            if (state.peers.isNotEmpty()) {
                Section("Drag to send") {
                    if (gateEnabled.value) {
                        Text("The portal gate is on. Drag a link, text, or file to the top of the screen and drop it into the portal.")
                    } else {
                        Text("Allow Portal to appear over other apps to drop links and text into a portal at the top of the screen.")
                        OutlinedButton(onClick = {
                            startActivity(
                                Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName")),
                            )
                        }) { Text("Turn on the portal gate") }
                    }
                }
            }

            if (state.transfers.isNotEmpty()) {
                Section("Transfers") {
                    state.transfers.values.sortedByDescending { it.id }.take(10).forEach { t ->
                        val direction = if (t.incoming) "from" else "to"
                        Text("${t.items} item(s) $direction ${t.peer} — ${t.state}")
                        if (t.total > 0u) {
                            LinearProgressIndicator(
                                progress = { (t.done.toDouble() / t.total.toDouble()).toFloat() },
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
            }

            Section("Relay (optional)") {
                var relay by remember { mutableStateOf(PortalCore.relay(this@MainActivity) ?: "") }
                Text(
                    "Used only when your devices cannot reach each other on the local network. " +
                        "Everything stays end-to-end encrypted.",
                    style = MaterialTheme.typography.bodySmall,
                )
                OutlinedTextField(
                    value = relay,
                    onValueChange = { relay = it },
                    label = { Text("host:port") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth().semantics { contentDescription = "relay address" },
                )
                OutlinedButton(onClick = { PortalCore.setRelay(this@MainActivity, relay) }) { Text("Save relay") }
            }

            Section("Received") {
                if (state.inbox.isEmpty()) Text("Nothing yet.")
                state.inbox.forEach { item ->
                    // Received items emerge from the portal.
                    androidx.compose.animation.AnimatedVisibility(
                        visible = true,
                        enter = androidx.compose.animation.scaleIn(initialScale = 0.6f) +
                            androidx.compose.animation.fadeIn(),
                    ) { InboxRow(item) }
                }
            }

            HorizontalDivider()
            TextButton(onClick = { startActivity(Intent(this@MainActivity, DragProbeActivity::class.java)) }) {
                Text("Experimental: drag overlay probe")
            }
        }
    }

    @Composable
    private fun InboxRow(item: InboxItem) {
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("From ${item.from}", style = MaterialTheme.typography.labelMedium)
                when (item) {
                    is InboxItem.Text -> {
                        Text(item.text, maxLines = 6)
                        Row {
                            TextButton(onClick = { copy(item.text) }) { Text("Copy") }
                            TextButton(onClick = { PortalCore.dismissInbox(item) }) { Text("Dismiss") }
                        }
                    }
                    is InboxItem.Link -> {
                        Text(item.url, maxLines = 3)
                        Row {
                            // Opening is always an explicit user action.
                            TextButton(onClick = { open(Uri.parse(item.url), null) }) { Text("Open") }
                            TextButton(onClick = { copy(item.url) }) { Text("Copy") }
                            TextButton(onClick = { PortalCore.dismissInbox(item) }) { Text("Dismiss") }
                        }
                    }
                    is InboxItem.Files -> {
                        item.files.forEach { f ->
                            val size = Formatter.formatShortFileSize(this@MainActivity, f.size.toLong())
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(f.name)
                                    Text(
                                        if (f.risky) "$size · potentially unsafe, not opened" else "$size · Downloads/Portal",
                                        style = MaterialTheme.typography.bodySmall,
                                    )
                                }
                                if (f.uri != null && !f.risky) {
                                    TextButton(onClick = { open(f.uri, contentResolver.getType(f.uri)) }) { Text("Open") }
                                }
                            }
                        }
                        TextButton(onClick = { PortalCore.dismissInbox(item) }) { Text("Dismiss") }
                    }
                }
            }
        }
    }

    @Composable
    private fun PairingDialog(pairing: PairingUi?) {
        when (pairing) {
            null -> {}
            PairingUi.Connecting -> AlertDialog(
                onDismissRequest = {},
                title = { Text("Pairing") },
                text = { Text("Connecting to your computer…") },
                confirmButton = {},
            )
            is PairingUi.Code -> AlertDialog(
                onDismissRequest = {},
                title = { Text("Check the code") },
                text = {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Does your computer show this code?")
                        Text(
                            pairing.sas.chunked(3).joinToString(" "),
                            style = MaterialTheme.typography.displaySmall,
                            fontFamily = FontFamily.Monospace,
                        )
                        Text("Only confirm if both screens match exactly.", style = MaterialTheme.typography.bodySmall)
                    }
                },
                confirmButton = { Button(onClick = { PortalCore.answerPairing(pairing.pairingId, true) }) { Text("They match") } },
                dismissButton = { TextButton(onClick = { PortalCore.answerPairing(pairing.pairingId, false) }) { Text("No") } },
            )
            is PairingUi.Done -> AlertDialog(
                onDismissRequest = PortalCore::clearPairing,
                title = { Text("Paired") },
                text = { Text("Paired with ${pairing.peer.name}.") },
                confirmButton = { Button(onClick = PortalCore::clearPairing) { Text("OK") } },
            )
            is PairingUi.Failed -> AlertDialog(
                onDismissRequest = PortalCore::clearPairing,
                title = { Text("Pairing failed") },
                text = { Text(pairing.reason) },
                confirmButton = { Button(onClick = PortalCore::clearPairing) { Text("OK") } },
            )
        }
    }

    @Composable
    private fun Section(title: String, content: @Composable () -> Unit) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            content()
        }
    }

    private fun copy(text: String) {
        getSystemService(ClipboardManager::class.java)
            .setPrimaryClip(ClipData.newPlainText("Portal", text))
    }

    private fun open(uri: Uri, type: String?) {
        val intent = Intent(Intent.ACTION_VIEW).apply {
            if (type != null) setDataAndType(uri, type) else data = uri
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        runCatching { startActivity(intent) }
    }
}
