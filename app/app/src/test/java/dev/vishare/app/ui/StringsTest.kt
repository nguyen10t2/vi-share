package dev.vishare.app.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Test

/** Bảng string vi/en không được thiếu trường — test bằng reflection trên data class. */
class StringsTest {

    @Test
    fun all_fields_filled_in_both_languages() {
        assertAllFilled(Strings.vi)
        assertAllFilled(Strings.en)
    }

    @Test
    fun languages_actually_differ() {
        assertNotEquals(Strings.vi.btnReceive, Strings.en.btnReceive)
        assertNotEquals(Strings.vi.statusReady, Strings.en.statusReady)
    }

    @Test
    fun of_maps_language_to_table() {
        assertEquals(Strings.vi, Strings.of(Language.VI))
        assertEquals(Strings.en, Strings.of(Language.EN))
    }

    private fun assertAllFilled(strings: Strings) {
        for (field in Strings::class.java.declaredFields) {
            if (field.type != String::class.java) continue
            field.isAccessible = true
            assertFalse("field '${field.name}' blank", field.get(strings).toString().isBlank())
        }
    }
}
