package dev.vishare.app.ui

import android.content.Context
import java.util.Locale

/** Chế độ giao diện — [SYSTEM] theo hệ điều hành. */
enum class ThemeMode { SYSTEM, LIGHT, DARK }

/** Ngôn ngữ giao diện. */
enum class Language {
    VI, EN;

    companion object {
        fun of(locale: Locale): Language = if (locale.language == "vi") VI else EN
    }
}

/** Cài đặt UI đang áp dụng. */
data class UiSettings(
    val themeMode: ThemeMode = ThemeMode.SYSTEM,
    val language: Language = Language.VI,
)

/** Đọc/ghi cài đặt UI qua SharedPreferences. */
class SettingsStore(context: Context) {
    private val prefs = context.getSharedPreferences("ui_settings", Context.MODE_PRIVATE)

    fun load(): UiSettings = UiSettings(
        themeMode = enumOr(prefs.getString(KEY_THEME, null), ThemeMode.SYSTEM),
        language = enumOr(prefs.getString(KEY_LANG, null), Language.of(Locale.getDefault())),
    )

    fun save(settings: UiSettings) {
        prefs.edit()
            .putString(KEY_THEME, settings.themeMode.name)
            .putString(KEY_LANG, settings.language.name)
            .apply()
    }

    private inline fun <reified T : Enum<T>> enumOr(raw: String?, default: T): T =
        enumValues<T>().firstOrNull { it.name == raw } ?: default

    private companion object {
        const val KEY_THEME = "theme_mode"
        const val KEY_LANG = "language"
    }
}
