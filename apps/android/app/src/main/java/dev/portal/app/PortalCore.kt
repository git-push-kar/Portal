package dev.portal.app

import android.content.Context
import android.os.Build
import android.provider.Settings
import java.io.File
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import uniffi.portal_uniffi.FfiNodeConfig
import uniffi.portal_uniffi.FfiNodeEvent
import uniffi.portal_uniffi.FfiNodeListener
import uniffi.portal_uniffi.FfiPeerInfo
import uniffi.portal_uniffi.FfiReceivedItem
import uniffi.portal_uniffi.PortalNode

/** What the pairing screen should show. */
sealed interface PairingUi {
    data object Connecting : PairingUi
    data class Code(val pairingId: ULong, val sas: String) : PairingUi
    data class Done(val peer: FfiPeerInfo) : PairingUi
    data class Failed(val reason: String) : PairingUi
}

sealed interface InboxItem {
    val from: String

    data class Text(override val from: String, val text: String) : InboxItem
    data class Link(override val from: String, val url: String) : InboxItem
    data class Files(override val from: String, val files: List<SavedFile>) : InboxItem
}

data class TransferUi(
    val id: ULong,
    val peer: String,
    val incoming: Boolean,
    val items: UInt,
    val done: ULong,
    val total: ULong,
    val state: String,
)

/** An incoming file request waiting for the user. */
data class RequestUi(
    val id: ULong,
    val from: String,
    val items: List<uniffi.portal_uniffi.FfiOfferItem>,
    val total: ULong,
)

data class PortalState(
    val ready: Boolean = false,
    val error: String? = null,
    val deviceName: String = "",
    val fingerprint: String = "",
    val port: Int = 0,
    val peers: List<FfiPeerInfo> = emptyList(),
    val pairing: PairingUi? = null,
    val inbox: List<InboxItem> = emptyList(),
    val transfers: Map<ULong, TransferUi> = emptyMap(),
    val requests: List<RequestUi> = emptyList(),
)

/**
 * Process-wide handle to the shared Rust node.
 *
 * Identity and peers live under `noBackupFilesDir`: the wrapped keys are
 * useless on another device (the Keystore key never leaves this one), so they
 * must never be restored from a backup. Received files land in app-private
 * storage first and are then published to Downloads/Portal.
 */
object PortalCore {
    const val PORT: UShort = 47100u
    private const val MAX_INBOX = 50

    private val _state = MutableStateFlow(PortalState())
    val state: StateFlow<PortalState> = _state

    @Volatile
    private var node: PortalNode? = null
    private lateinit var appContext: Context

    @Synchronized
    fun start(context: Context): PortalNode? {
        node?.let { return it }
        appContext = context.applicationContext
        return runCatching {
            val dataDir = File(appContext.noBackupFilesDir, "identity")
            val incoming = File(appContext.filesDir, "incoming")
            val started = PortalNode.start(
                FfiNodeConfig(
                    dataDir = dataDir.absolutePath,
                    downloadDir = incoming.absolutePath,
                    deviceName = deviceName(appContext),
                    listenPort = PORT,
                    advertise = emptyList(),
                    relay = relay(appContext),
                ),
                AndroidKeystoreProtector(appContext),
                Listener,
            )
            node = started
            GateDrop.cleanOutgoing(appContext)
            DirectShare.publish(appContext, started.peers())
            _state.update {
                it.copy(
                    ready = true,
                    error = null,
                    deviceName = deviceName(appContext),
                    fingerprint = started.fingerprint(),
                    port = started.port().toInt(),
                    peers = started.peers(),
                )
            }
            started
        }.onFailure { error ->
            _state.update { it.copy(ready = false, error = error.message ?: error.toString()) }
        }.getOrNull()
    }

    fun node(): PortalNode? = node

    /** [start] on a background thread; state updates arrive through [state]. */
    fun startAsync(context: Context) {
        val app = context.applicationContext
        if (node != null) return
        Thread({ start(app) }, "portal-start").start()
    }

    private const val KEY_RELAY = "relay"

    fun relay(context: Context): String? =
        context.getSharedPreferences("portal", Context.MODE_PRIVATE).getString(KEY_RELAY, null)
            ?.trim()?.takeIf { it.isNotEmpty() }

    /** Saves the relay address (host:port, empty to disable) and restarts the node. */
    @Synchronized
    fun setRelay(context: Context, address: String) {
        context.getSharedPreferences("portal", Context.MODE_PRIVATE).edit()
            .putString(KEY_RELAY, address.trim()).apply()
        node?.shutdown()
        node = null
        start(context)
    }

    fun beginPairing(qrText: String) {
        val n = node ?: return
        _state.update { it.copy(pairing = PairingUi.Connecting) }
        runCatching { n.pairWithQr(qrText.trim()) }
            .onFailure { e -> _state.update { it.copy(pairing = PairingUi.Failed(e.userMessage())) } }
    }

    fun answerPairing(pairingId: ULong, accept: Boolean) {
        node?.confirmPairing(pairingId, accept)
        if (!accept) _state.update { it.copy(pairing = PairingUi.Failed("You rejected the code")) }
    }

    fun clearPairing() = _state.update { it.copy(pairing = null) }

    fun forget(peer: FfiPeerInfo) {
        val n = node ?: return
        runCatching { n.forgetPeer(peer.deviceIdHex) }
        _state.update { it.copy(peers = n.peers()) }
        if (::appContext.isInitialized) DirectShare.publish(appContext, n.peers())
    }

    fun dismissInbox(item: InboxItem) = _state.update { it.copy(inbox = it.inbox - item) }

    /** Answers an incoming file request (from the dialog or the notification). */
    fun respond(context: Context, id: ULong, accept: Boolean, always: Boolean) {
        node?.respondTransfer(id, accept, always)
        TransferNotifications.clearRequest(context, id)
        _state.update { s -> s.copy(requests = s.requests.filterNot { it.id == id }, peers = node?.peers() ?: s.peers) }
    }

    fun setAutoAccept(peer: FfiPeerInfo, value: Boolean) {
        val n = node ?: return
        runCatching { n.setAutoAccept(peer.deviceIdHex, value) }
        _state.update { it.copy(peers = n.peers()) }
    }

    private const val PREFS = "portal"
    private const val KEY_PREFERRED = "preferred_peer"

    /** The device the gate and quick sends target: last chosen, else first. */
    fun preferredPeer(): FfiPeerInfo? {
        val peers = _state.value.peers
        if (!::appContext.isInitialized) return peers.firstOrNull()
        val id = appContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY_PREFERRED, null)
        return peers.firstOrNull { it.deviceIdHex == id } ?: peers.firstOrNull()
    }

    fun setPreferredPeer(id: String) {
        if (!::appContext.isInitialized) return
        appContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(KEY_PREFERRED, id).apply()
    }

    /**
     * Sends items dropped on the gate to the preferred device. Blocking;
     * call from a background thread.
     */
    fun sendDropped(context: Context, items: List<SharedItem>): Result<Unit> = runCatching {
        val n = node ?: error("Portal is not running")
        val peer = preferredPeer() ?: error("Pair a computer first")
        items.forEach { item ->
            when (item) {
                is SharedItem.Text -> n.sendText(peer.deviceIdHex, item.text)
                is SharedItem.Link -> n.sendText(peer.deviceIdHex, item.url)
                is SharedItem.Content -> {}
            }
        }
        val files = items.filterIsInstance<SharedItem.Content>()
        // Dropped files were copied into app storage: send them as paths.
        val copies = files.filter { it.uri.scheme == "file" }.mapNotNull { it.uri.path }
        if (copies.isNotEmpty()) n.sendPaths(peer.deviceIdHex, copies)
        val streams = files.filter { it.uri.scheme == "content" }
        if (streams.isNotEmpty()) {
            n.sendItems(peer.deviceIdHex, streams.map { ContentUriSource(context.contentResolver, it) })
        }
    }

    private fun deviceName(context: Context): String =
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
            ?: "${Build.MANUFACTURER} ${Build.MODEL}"

    private fun pushInbox(item: InboxItem) =
        _state.update { it.copy(inbox = (listOf(item) + it.inbox).take(MAX_INBOX)) }

    private fun updateTransfer(id: ULong, f: (TransferUi) -> TransferUi) =
        _state.update { s -> s.transfers[id]?.let { s.copy(transfers = s.transfers + (id to f(it))) } ?: s }

    /**
     * Called on a Rust background thread; only touches thread-safe state.
     * Must never throw: an exception from this callback is fatal in UniFFI.
     */
    private object Listener : FfiNodeListener {
        override fun onEvent(event: FfiNodeEvent) {
            try {
                handle(event)
            } catch (e: Throwable) {
                android.util.Log.e("Portal", "event handling failed", e)
            }
        }

        private fun handle(event: FfiNodeEvent) {
            when (event) {
                is FfiNodeEvent.PairingCode ->
                    _state.update { it.copy(pairing = PairingUi.Code(event.pairingId, event.sas)) }
                is FfiNodeEvent.Paired -> {
                    _state.update {
                        it.copy(pairing = PairingUi.Done(event.peer), peers = node?.peers() ?: it.peers)
                    }
                    DirectShare.publish(appContext, _state.value.peers)
                }
                is FfiNodeEvent.PairingFailed ->
                    _state.update { it.copy(pairing = PairingUi.Failed(event.reason)) }
                is FfiNodeEvent.TextReceived -> {
                    pushInbox(InboxItem.Text(event.peer.name, event.text))
                    Notifications.received(appContext, event.peer.name, event.text, isLink = false)
                }
                is FfiNodeEvent.UrlReceived -> {
                    pushInbox(InboxItem.Link(event.peer.name, event.url))
                    Notifications.received(appContext, event.peer.name, event.url, isLink = true)
                }
                is FfiNodeEvent.TransferRequest -> {
                    _state.update {
                        it.copy(requests = it.requests + RequestUi(event.transferId, event.peer.name, event.items, event.totalBytes))
                    }
                    TransferNotifications.request(appContext, event.transferId, event.peer.name, event.items, event.totalBytes)
                }
                is FfiNodeEvent.TransferStarted -> {
                    if (event.incoming) {
                        TransferNotifications.started(appContext, event.transferId, event.peer.name, event.totalBytes)
                    }
                    startTransfer(event)
                }
                else -> handleRest(event)
            }
        }

        private fun startTransfer(event: FfiNodeEvent.TransferStarted) = _state.update {
            it.copy(
                transfers = it.transfers + (
                    event.transferId to TransferUi(
                        event.transferId, event.peer.name, event.incoming, event.items,
                        0u, event.totalBytes, if (event.incoming) "in progress" else "waiting for the other device",
                    )
                    ),
            )
        }

        private fun handleRest(event: FfiNodeEvent) {
            when (event) {
                is FfiNodeEvent.TransferProgress -> {
                    updateTransfer(event.transferId) { it.copy(done = event.done, total = event.total, state = "in progress") }
                    val t = _state.value.transfers[event.transferId]
                    if (t?.incoming == true) {
                        TransferNotifications.progress(appContext, event.transferId, t.peer, event.done, event.total)
                    }
                }
                is FfiNodeEvent.TransferCompleted -> {
                    updateTransfer(event.transferId) { it.copy(done = it.total, state = "done") }
                    if (event.incoming) publish(event.transferId, event.peer.name, event.items)
                }
                is FfiNodeEvent.TransferFailed -> {
                    updateTransfer(event.transferId) { it.copy(state = "failed: ${event.reason}") }
                    TransferNotifications.failed(appContext, event.transferId)
                    _state.update { s -> s.copy(requests = s.requests.filterNot { it.id == event.transferId }) }
                }
                else -> {}
            }
        }

        private fun publish(id: ULong, from: String, items: List<FfiReceivedItem>) {
            val saved = items.map { Downloads.publish(appContext, it) }
            pushInbox(InboxItem.Files(from, saved))
            TransferNotifications.completed(appContext, id, from, saved)
        }
    }
}
