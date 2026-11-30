package dev.vishare.app.ui

import android.content.Context
import androidx.core.content.edit

/** Chế độ giao diện — chỉ SÁNG/TỐI, mặc định TỐI (không theo hệ thống). */
enum class ThemeMode { DARK, LIGHT }

/** Ngôn ngữ giao diện — chỉ VI/EN, mặc định VI. */
enum class Language { VI, EN }

/** Cài đặt UI đang áp dụng. */
data class UiSettings(
    val themeMode: ThemeMode = ThemeMode.DARK,
    val language: Language = Language.VI,
)

/** Đọc/ghi cài đặt UI qua SharedPreferences. */
class SettingsStore(context: Context) {
    private val prefs = context.getSharedPreferences("ui_settings", Context.MODE_PRIVATE)

    fun load(): UiSettings = UiSettings(
        // Giá trị cũ có thể là "SYSTEM" (đã bỏ) → về DARK.
        themeMode = enumOr(prefs.getString(KEY_THEME, null), ThemeMode.DARK),
        language = enumOr(prefs.getString(KEY_LANG, null), Language.VI),
    )

    fun save(settings: UiSettings) {
        prefs.edit {
            putString(KEY_THEME, settings.themeMode.name)
            putString(KEY_LANG, settings.language.name)
        }
    }

    private inline fun <reified T : Enum<T>> enumOr(raw: String?, default: T): T =
        enumValues<T>().firstOrNull { it.name == raw } ?: default

    private companion object {
        const val KEY_THEME = "theme_mode"
        const val KEY_LANG = "language"
    }
}
