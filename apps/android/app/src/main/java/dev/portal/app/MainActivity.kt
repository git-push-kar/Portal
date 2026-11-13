package dev.portal.app

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color as AndroidColor
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.text.format.Formatter
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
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
        // Dark app: draw behind the system bars with light icons.
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
        )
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
        val busy = state.transfers.values.any { it.state == "in progress" }
        val paired = state.peers.isNotEmpty()
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 4.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                PortalRing(size = 44.dp, busy = busy)
                Column {
                    Text("Portal", style = MaterialTheme.typography.headlineSmall)
                    if (state.ready) {
                        Text(
                            "${state.deviceName} · ${state.fingerprint}",
                            style = MaterialTheme.typography.bodySmall,
                            color = PortalMuted,
                            fontFamily = FontFamily.Monospace,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            if (!state.ready) {
                PortalCard(modifier = Modifier.springIn()) {
                    Text("Portal could not start: ${state.error ?: "starting…"}", color = PortalMuted)
                }
                return@Column
            }

            if (paired) SendCard(state, busy) else PairCard(first = true)

            if (!notificationsOn.value) {
                PortalCard(modifier = Modifier.springIn(1), title = "Notifications are off") {
                    Muted("Text, links, and file requests from your computer appear as notifications. Turn them on so you see them.")
                    FilledTonalButton(onClick = {
                        startActivity(
                            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                                .putExtra(Settings.EXTRA_APP_PACKAGE, packageName),
                        )
                    }) { Text("Turn on notifications") }
                }
            }

            if (state.transfers.isNotEmpty()) {
                PortalCard(modifier = Modifier.springIn(1).animateContentSize(), title = "Transfers") {
                    state.transfers.values.sortedByDescending { it.id }.take(10).forEach { t ->
                        key(t.id) { TransferRow(t) }
                    }
                }
            }

            SectionLabel("Received")
            if (state.inbox.isEmpty()) {
                Muted("Nothing yet. Text, links, and files from your computer appear here.", Modifier.padding(horizontal = 4.dp))
            }
            state.inbox.forEach { item ->
                // Received items spring out of the portal.
                key(item) { InboxRow(item) }
            }

            if (paired) {
                SectionLabel("Devices")
                PortalCard(modifier = Modifier.springIn(2)) {
                    state.peers.forEachIndexed { i, peer ->
                        if (i > 0) HorizontalDivider(color = PortalLine)
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(peer.name, style = MaterialTheme.typography.titleMedium)
                                Text(
                                    peer.fingerprint,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = PortalMuted,
                                    fontFamily = FontFamily.Monospace,
                                )
                            }
                            TextButton(onClick = { PortalCore.forget(peer) }) { Text("Forget", color = PortalMuted) }
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text("Always allow files", modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                            Switch(
                                checked = peer.autoAccept,
                                onCheckedChange = { PortalCore.setAutoAccept(peer, it) },
                            )
                        }
                    }
                }

                PortalCard(modifier = Modifier.springIn(3), title = "Drag to send") {
                    if (gateEnabled.value) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Box(Modifier.size(8.dp).clip(CircleShape).background(PortalOk))
                            Text("The portal gate is on", style = MaterialTheme.typography.bodyMedium)
                        }
                        Muted("Drag a link, text, or file to the top of the screen and drop it into the portal.")
                    } else {
                        Muted("Allow Portal to appear over other apps to drop links and text into a portal at the top of the screen.")
                        FilledTonalButton(onClick = {
                            startActivity(
                                Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName")),
                            )
                        }) { Text("Turn on the portal gate") }
                    }
                }

                PairCard(first = false)
            }

            AppearanceCard(
                canPreview = gateEnabled.value,
                onPreview = { GatePreview.show(this@MainActivity) },
                modifier = Modifier.springIn(5),
            )

            RelayCard()

            TextButton(
                onClick = { startActivity(Intent(this@MainActivity, DragProbeActivity::class.java)) },
                modifier = Modifier.align(Alignment.CenterHorizontally),
            ) {
                Text("Experimental: drag overlay probe", color = PortalMuted, style = MaterialTheme.typography.bodySmall)
            }
        }
    }

    /** The main action once paired: the portal and a way to put files in it. */
    @Composable
    private fun SendCard(state: PortalState, busy: Boolean) {
        val target = PortalCore.preferredPeer()?.name ?: state.peers.first().name
        PortalCard(modifier = Modifier.springIn()) {
            Column(
                modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                PortalRing(size = 148.dp, busy = busy)
                Text(
                    if (busy) "Going through…" else "Ready to send",
                    style = MaterialTheme.typography.titleLarge,
                )
                Muted("to $target, end-to-end encrypted", textAlign = TextAlign.Center)
                Spacer(Modifier.height(6.dp))
                Button(
                    onClick = { pickFiles.launch(arrayOf("*/*")) },
                    modifier = Modifier.fillMaxWidth().height(52.dp),
                    shape = MaterialTheme.shapes.medium,
                ) { Text("Send files…") }
                Muted("Or use Share → “Send with Portal” from any app.", textAlign = TextAlign.Center)
            }
        }
    }

    /**
     * Pairing. The first pairing is the whole point of the screen; later it
     * folds away unless a code is waiting in the field.
     */
    @Composable
    private fun PairCard(first: Boolean) {
        var code by pasted
        var expanded by remember { mutableStateOf(false) }
        val open = first || expanded || code.isNotBlank()
        PortalCard(modifier = Modifier.springIn(if (first) 0 else 4)) {
            if (first) {
                Column(
                    modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    PortalRing(size = 132.dp)
                    Text("Pair with a computer", style = MaterialTheme.typography.titleLarge)
                    Muted("Open Portal on your computer, choose “Pair a phone”, and scan the code.", textAlign = TextAlign.Center)
                }
            } else {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(MaterialTheme.shapes.small)
                        .clickable { expanded = !open },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("Pair another computer", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                    Text(if (open) "Hide" else "Show", color = PortalMuted, style = MaterialTheme.typography.labelLarge)
                }
            }
            AnimatedVisibility(
                visible = open,
                enter = expandVertically(spring(dampingRatio = 0.8f, stiffness = Spring.StiffnessMediumLow)) + fadeIn(),
                exit = shrinkVertically() + fadeOut(),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Button(
                        onClick = { scan() },
                        modifier = Modifier.fillMaxWidth().height(52.dp),
                        shape = MaterialTheme.shapes.medium,
                    ) { Text("Scan pairing code") }
                    OutlinedTextField(
                        value = code,
                        onValueChange = { code = it },
                        label = { Text("…or paste the code") },
                        singleLine = true,
                        shape = MaterialTheme.shapes.medium,
                        modifier = Modifier.fillMaxWidth().semantics { contentDescription = "pairing code input" },
                    )
                    FilledTonalButton(
                        enabled = code.isNotBlank(),
                        onClick = {
                            PortalCore.beginPairing(code)
                            code = ""
                        },
                        modifier = Modifier.fillMaxWidth(),
                        shape = MaterialTheme.shapes.medium,
                    ) { Text("Pair") }
                }
            }
        }
    }

    @Composable
    private fun RelayCard() {
        var relay by remember { mutableStateOf(PortalCore.relay(this@MainActivity) ?: "") }
        var expanded by remember { mutableStateOf(false) }
        PortalCard(modifier = Modifier.springIn(5)) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(MaterialTheme.shapes.small)
                    .clickable { expanded = !expanded },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text("Relay", style = MaterialTheme.typography.titleMedium)
                    Text(
                        if (relay.isBlank()) "Optional · not set" else "Optional · $relay",
                        style = MaterialTheme.typography.bodySmall,
                        color = PortalMuted,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(if (expanded) "Hide" else "Show", color = PortalMuted, style = MaterialTheme.typography.labelLarge)
            }
            AnimatedVisibility(
                visible = expanded,
                enter = expandVertically(spring(dampingRatio = 0.8f, stiffness = Spring.StiffnessMediumLow)) + fadeIn(),
                exit = shrinkVertically() + fadeOut(),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Muted(
                        "Used only when your devices cannot reach each other on the local network. " +
                            "Everything stays end-to-end encrypted.",
                    )
                    OutlinedTextField(
                        value = relay,
                        onValueChange = { relay = it },
                        label = { Text("host:port") },
                        singleLine = true,
                        shape = MaterialTheme.shapes.medium,
                        modifier = Modifier.fillMaxWidth().semantics { contentDescription = "relay address" },
                    )
                    FilledTonalButton(
                        onClick = { PortalCore.setRelay(this@MainActivity, relay) },
                        shape = MaterialTheme.shapes.medium,
                    ) { Text("Save relay") }
                }
            }
        }
    }

    @Composable
    private fun TransferRow(t: TransferUi) {
        val failed = t.state.startsWith("failed")
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "${t.items} item(s) ${if (t.incoming) "from" else "to"} ${t.peer}",
                    modifier = Modifier.weight(1f),
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    t.state,
                    style = MaterialTheme.typography.labelMedium,
                    color = when {
                        failed -> PortalDanger
                        t.state == "done" -> PortalOk
                        else -> PortalMuted
                    },
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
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
        }
    }

    @Composable
    private fun InboxRow(item: InboxItem) {
        PortalCard(modifier = Modifier.springIn()) {
            Text("From ${item.from}", style = MaterialTheme.typography.labelMedium, color = PortalMuted)
            when (item) {
                is InboxItem.Text -> {
                    Text(item.text, maxLines = 6, overflow = TextOverflow.Ellipsis)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilledTonalButton(onClick = { copy(item.text) }) { Text("Copy") }
                        TextButton(onClick = { PortalCore.dismissInbox(item) }) { Text("Dismiss", color = PortalMuted) }
                    }
                }
                is InboxItem.Link -> {
                    Text(item.url, maxLines = 3, overflow = TextOverflow.Ellipsis, color = PortalAccent2)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        // Opening is always an explicit user action.
                        FilledTonalButton(onClick = { open(Uri.parse(item.url), null) }) { Text("Open") }
                        TextButton(onClick = { copy(item.url) }) { Text("Copy") }
                        TextButton(onClick = { PortalCore.dismissInbox(item) }) { Text("Dismiss", color = PortalMuted) }
                    }
                }
                is InboxItem.Files -> {
                    item.files.forEach { f ->
                        val size = Formatter.formatShortFileSize(this@MainActivity, f.size.toLong())
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(f.name, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                Text(
                                    if (f.risky) "$size · potentially unsafe, not opened" else "$size · Downloads/Portal",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = if (f.risky) PortalDanger else PortalMuted,
                                )
                            }
                            if (f.uri != null && !f.risky) {
                                FilledTonalButton(onClick = { open(f.uri, contentResolver.getType(f.uri)) }) { Text("Open") }
                            }
                        }
                    }
                    TextButton(onClick = { PortalCore.dismissInbox(item) }) { Text("Dismiss", color = PortalMuted) }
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
                icon = { PortalRing(size = 64.dp, busy = true) },
                title = { Text("Pairing") },
                text = { Text("Connecting to your computer…", modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center) },
                confirmButton = {},
            )
            is PairingUi.Code -> AlertDialog(
                onDismissRequest = {},
                title = { Text("Check the code") },
                text = {
                    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                        Text("Does your computer show this code?")
                        CodeTiles(pairing.sas)
                        Muted("Only confirm if both screens match exactly.")
                    }
                },
                confirmButton = { Button(onClick = { PortalCore.answerPairing(pairing.pairingId, true) }) { Text("They match") } },
                dismissButton = { TextButton(onClick = { PortalCore.answerPairing(pairing.pairingId, false) }) { Text("No") } },
            )
            is PairingUi.Done -> AlertDialog(
                onDismissRequest = PortalCore::clearPairing,
                icon = { PortalRing(size = 64.dp) },
                title = { Text("Paired") },
                text = { Text("Paired with ${pairing.peer.name}.", modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center) },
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

    /** The six-digit code as tiles, in two groups of three, springing in one by one. */
    @Composable
    private fun CodeTiles(sas: String) {
        Row(
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = sas.chunked(3).joinToString(" ") },
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            sas.forEachIndexed { i, digit ->
                if (i > 0) Spacer(Modifier.width(if (i == sas.length / 2) 14.dp else 5.dp))
                Surface(
                    modifier = Modifier.springIn(i).size(width = 36.dp, height = 48.dp),
                    shape = RoundedCornerShape(10.dp),
                    color = PortalVoid,
                    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Text(digit.toString(), style = MaterialTheme.typography.titleLarge, fontFamily = FontFamily.Monospace)
                    }
                }
            }
        }
    }

    @Composable
    private fun SectionLabel(title: String) {
        Text(
            title,
            style = MaterialTheme.typography.labelLarge,
            color = PortalMuted,
            modifier = Modifier.padding(start = 4.dp, top = 8.dp),
        )
    }

    @Composable
    private fun Muted(text: String, modifier: Modifier = Modifier, textAlign: TextAlign? = null) {
        Text(text, modifier = modifier, style = MaterialTheme.typography.bodyMedium, color = PortalMuted, textAlign = textAlign)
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
