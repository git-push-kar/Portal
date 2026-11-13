package dev.portal.app

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color

/**
 * One colour theme. The same six exist on Windows (ui/themes.css and
 * PALETTES in src-tauri/src/gate.rs), so both devices can match.
 */
data class PortalPalette(
    val id: String,
    val name: String,
    /** The two colours that drift round the portal's rim. */
    val a: Color,
    val b: Color,
    /** The dark band in the rim, and a third tone in it. */
    val shadow: Color,
    val third: Color,
    /** Light on the rim's hairline. */
    val glint: Color,
    /** The lens's dark centre. */
    val core: Color,
    /** Main buttons and switches, and the text on them. */
    val primary: Color,
    val onPrimary: Color,
    val danger: Color,
    /** Rim colours of the drag gate after a send went through, or failed. */
    val sentA: Color,
    val sentB: Color,
    val failA: Color,
    val failB: Color,
)

/** What the drag gate opens into at the top of the screen. */
enum class GateShape(val id: String, val title: String, val note: String) {
    Portal("portal", "Portal", "A half circle that opens under your finger"),
    Horizon("horizon", "Horizon", "A half oval across the whole top edge"),
}

/**
 * The chosen theme and gate shape. Compose state, so every screen and the
 * drag gate (same process) follow a change at once; kept in preferences.
 */
object Appearance {
    private fun c(rgb: Long) = Color(0xFF000000 or rgb)

    val palettes = listOf(
        PortalPalette(
            "indigo", "Indigo dawn",
            a = c(0x7B86F7), b = c(0x8FC7F5), shadow = c(0x1C2052), third = c(0xC9A9B4), glint = c(0xFFF6EE),
            core = c(0x07080D), primary = c(0x6F7AEC), onPrimary = c(0xFFFFFF), danger = c(0xEE7A8C),
            sentA = c(0x6DD3A6), sentB = c(0x8FC7F5), failA = c(0xEE7A8C), failB = c(0xF3C3A4),
        ),
        // "Sent" is sky here, so it does not blend into the teal rim.
        PortalPalette(
            "teal", "Aurora teal",
            a = c(0x4FD1C5), b = c(0x7FB7FF), shadow = c(0x0F2A3A), third = c(0x2E6F8E), glint = c(0xE8FFF6),
            core = c(0x060C0E), primary = c(0x3FB8AD), onPrimary = c(0x04211E), danger = c(0xEE7A8C),
            sentA = c(0x8FC7F5), sentB = c(0xD4ECFF), failA = c(0xEE7A8C), failB = c(0xF3C3A4),
        ),
        // A deeper red for failure, so it stands apart from the orange.
        PortalPalette(
            "ember", "Ember",
            a = c(0xFF9A6B), b = c(0xFFC98A), shadow = c(0x3A1620), third = c(0xD9707A), glint = c(0xFFF1E0),
            core = c(0x0D0708), primary = c(0xF0875A), onPrimary = c(0x2A0E05), danger = c(0xE5484D),
            sentA = c(0x6DD3A6), sentB = c(0xB8E8A0), failA = c(0xE5484D), failB = c(0xFF8A80),
        ),
        PortalPalette(
            "orchid", "Orchid dusk",
            a = c(0xB08CFF), b = c(0xF2A6D8), shadow = c(0x2A1848), third = c(0x7F6BD6), glint = c(0xFFEFF8),
            core = c(0x0A0710), primary = c(0x9A78F0), onPrimary = c(0xFFFFFF), danger = c(0xEE7A8C),
            sentA = c(0x6DD3A6), sentB = c(0x8FC7F5), failA = c(0xEE7A8C), failB = c(0xF3C3A4),
        ),
        // Nearly colourless: only results carry colour.
        PortalPalette(
            "mono", "Mono glass",
            a = c(0xC9D1E6), b = c(0x8E9AB8), shadow = c(0x1A1E2A), third = c(0x5C6782), glint = c(0xFFFFFF),
            core = c(0x08090C), primary = c(0xD5DBE9), onPrimary = c(0x12151D), danger = c(0xEE7A8C),
            sentA = c(0x6DD3A6), sentB = c(0xA8EBCB), failA = c(0xEE7A8C), failB = c(0xF3C3A4),
        ),
        PortalPalette(
            "ocean", "Deep ocean",
            a = c(0x3F8CFF), b = c(0x56D8F5), shadow = c(0x0A1C44), third = c(0x2A5BD7), glint = c(0xEAF6FF),
            core = c(0x050810), primary = c(0x3A7FF0), onPrimary = c(0xFFFFFF), danger = c(0xEE7A8C),
            sentA = c(0x6DD3A6), sentB = c(0x56D8F5), failA = c(0xEE7A8C), failB = c(0xF3C3A4),
        ),
    )

    private const val PREFS = "portal"
    private const val KEY_THEME = "appearance_theme"
    private const val KEY_GATE = "appearance_gate"
    private var loaded = false

    var palette by mutableStateOf(palettes[0])
        private set
    var shape by mutableStateOf(GateShape.Portal)
        private set

    /** Reads the saved choice once; safe to call from every entry point. */
    fun init(context: Context) {
        if (loaded) return
        loaded = true
        val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        palette = palettes.firstOrNull { it.id == prefs.getString(KEY_THEME, null) } ?: palettes[0]
        shape = GateShape.values().firstOrNull { it.id == prefs.getString(KEY_GATE, null) } ?: GateShape.Portal
    }

    fun choose(context: Context, value: PortalPalette) {
        palette = value
        save(context)
    }

    fun choose(context: Context, value: GateShape) {
        shape = value
        save(context)
    }

    private fun save(context: Context) {
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString(KEY_THEME, palette.id)
            .putString(KEY_GATE, shape.id)
            .apply()
    }
}
