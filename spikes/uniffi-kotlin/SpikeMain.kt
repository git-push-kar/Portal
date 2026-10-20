import kotlinx.coroutines.runBlocking
import uniffi.portal_uniffi.coreVersion
import uniffi.portal_uniffi.pairingSpike
import uniffi.portal_uniffi.pairingSpikeAsync

fun main() {
    val version = coreVersion()
    check(version == "0.1.0") { "unexpected version: $version" }

    val sync = pairingSpike()
    check(sync.ok) { sync.error }
    check(sync.messages == 3u) { "expected 3 messages" }
    check(sync.sas.length == 6) { "expected 6-digit SAS" }
    check(sync.bothFinished) { "handshake did not finish" }

    val async = runBlocking { pairingSpikeAsync() }
    check(async.ok) { async.error }
    check(async.sas == async.sas) { "SAS missing" }

    println("kotlin_ffi=ok version=$version sync_sas=${sync.sas} async_sas=${async.sas} messages=${sync.messages}")
}
