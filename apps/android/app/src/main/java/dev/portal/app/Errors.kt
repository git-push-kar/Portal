package dev.portal.app

import uniffi.portal_uniffi.FfiException

/** A short, human-readable message for errors that cross the FFI boundary. */
fun Throwable.userMessage(): String = when (this) {
    is FfiException.Keystore -> detail
    is FfiException.Pairing -> detail
    is FfiException.Channel -> detail
    is FfiException.InvalidState -> detail
    else -> message ?: javaClass.simpleName
}.substringAfterLast("channel: ").replaceFirstChar { it.uppercase() }
