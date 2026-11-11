package dev.portal.app

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat

class DragProbeActivity : ComponentActivity() {
    private val overlayGranted = mutableStateOf(false)
    private val serviceRunning = mutableStateOf(false)

    private val notificationPermission = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) {
        startProbeInternal()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        overlayGranted.value = Settings.canDrawOverlays(this)

        setContent {
            MaterialTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .verticalScroll(rememberScrollState())
                            .padding(24.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp)
                    ) {
                        Text("Portal drag probe", style = MaterialTheme.typography.headlineSmall)
                        Text("Phase 0 experiment. The overlay logs drag metadata only. It does not read file contents.")
                        Text("Overlay permission: ${if (overlayGranted.value) "granted" else "not granted"}")
                        Text("Service: ${if (serviceRunning.value) "running" else "stopped"}")

                        Button(onClick = {
                            if (!Settings.canDrawOverlays(this@DragProbeActivity)) {
                                startActivity(
                                    Intent(
                                        Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                                        Uri.parse("package:$packageName")
                                    )
                                )
                            } else {
                                startProbe()
                            }
                        }) {
                            Text("Grant permission or start probe")
                        }

                        OutlinedButton(onClick = {
                            stopService(Intent(this@DragProbeActivity, DragProbeService::class.java))
                            serviceRunning.value = false
                        }) {
                            Text("Stop probe")
                        }

                        HorizontalDivider()

                        OutlinedButton(onClick = {
                            // The real Android share sheet, as WhatsApp and other apps open it.
                            val send = Intent(Intent.ACTION_SEND).setType("text/plain")
                                .putExtra(Intent.EXTRA_TEXT, "Sent from the share sheet in one tap")
                            startActivity(Intent.createChooser(send, null))
                        }) {
                            Text("Open the Android share sheet")
                        }

                        OutlinedButton(onClick = { GatePreview.show(this@DragProbeActivity) }) {
                            Text("Preview the portal gate")
                        }

                        Text("Drag source for testing", style = MaterialTheme.typography.titleMedium)
                        Text("Long-press and drag this link to the top of the screen. It starts a global drag, like Chrome does.")
                        androidx.compose.ui.viewinterop.AndroidView(
                            factory = { ctx ->
                                android.widget.TextView(ctx).apply {
                                    text = TEST_LINK
                                    textSize = 18f
                                    setPadding(32, 32, 32, 32)
                                    setBackgroundColor(0x227C4DFF)
                                    contentDescription = "drag test link"
                                    setOnLongClickListener { v ->
                                        v.startDragAndDrop(
                                            android.content.ClipData.newPlainText("link", TEST_LINK),
                                            android.view.View.DragShadowBuilder(v),
                                            null,
                                            android.view.View.DRAG_FLAG_GLOBAL,
                                        )
                                    }
                                }
                            },
                        )

                        DragSource("drag test file", "Drag a test file (report.pdf)") { v ->
                            val dir = java.io.File(cacheDir, "drag").apply { mkdirs() }
                            val file = java.io.File(dir, "report.pdf").apply {
                                writeBytes("%PDF-1.4\n% Portal drag test\n".toByteArray() + ByteArray(20_000) { (it % 251).toByte() })
                            }
                            val uri = androidx.core.content.FileProvider.getUriForFile(this@DragProbeActivity, "dev.portal.app.files", file)
                            val clip = android.content.ClipData(
                                "report.pdf", arrayOf("application/pdf"), android.content.ClipData.Item(uri),
                            )
                            v.startDragAndDrop(
                                clip, android.view.View.DragShadowBuilder(v), null,
                                android.view.View.DRAG_FLAG_GLOBAL or android.view.View.DRAG_FLAG_GLOBAL_URI_READ,
                            )
                        }
                        DragSource("drag test shortcut", "Drag an app shortcut (must be ignored)") { v ->
                            val clip = android.content.ClipData.newIntent(
                                "shortcut", Intent(Intent.ACTION_MAIN).setClassName("dev.portal.app", "dev.portal.app.MainActivity"),
                            )
                            v.startDragAndDrop(clip, android.view.View.DragShadowBuilder(v), null, android.view.View.DRAG_FLAG_GLOBAL)
                        }

                        HorizontalDivider()

                        Text("Manual test", style = MaterialTheme.typography.titleMedium)
                        Text(
                            "Start the probe, open Files or Photos, long-press an item, drag it to the right edge, " +
                                "and drop it on the probe strip. Record whether the drag starts and whether a drop arrives."
                        )
                        Text(
                            "A drop is only expected when the source app starts a global drag. " +
                                "The Share sheet remains the required fallback."
                        )
                    }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        overlayGranted.value = Settings.canDrawOverlays(this)
    }

    private fun startProbe() {
        if (Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            notificationPermission.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            startProbeInternal()
        }
    }

    private fun startProbeInternal() {
        if (!Settings.canDrawOverlays(this)) return
        ContextCompat.startForegroundService(this, Intent(this, DragProbeService::class.java))
        serviceRunning.value = true
    }
}

private const val TEST_LINK = "https://example.com/through-the-portal"

@androidx.compose.runtime.Composable
private fun DragSource(description: String, label: String, start: (android.view.View) -> Boolean) {
    androidx.compose.ui.viewinterop.AndroidView(
        factory = { ctx ->
            android.widget.TextView(ctx).apply {
                text = label
                textSize = 16f
                setPadding(32, 28, 32, 28)
                setBackgroundColor(0x224DE8FF)
                contentDescription = description
                setOnLongClickListener { start(it) }
            }
        },
    )
}
