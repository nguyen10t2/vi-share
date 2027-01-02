package dev.vishare.app.transfer

import org.junit.Assert.assertEquals
import org.junit.Test

/** Test sanitize tên file từ metadata peer — path traversal, control chars. */
class FileNameSanitizeTest {

    @Test
    fun keeps_simple_names() {
        assertEquals("hello.txt", sanitizeFileName("hello.txt"))
        assertEquals("photo.jpg", sanitizeFileName("photo.jpg"))
    }

    @Test
    fun strips_path_components() {
        assertEquals("x", sanitizeFileName("../../x"))
        assertEquals("c.txt", sanitizeFileName("/a/b/c.txt"))
        assertEquals("file.txt", sanitizeFileName("C:\\path\\file.txt"))
    }

    @Test
    fun blocks_dot_and_empty() {
        assertEquals("received.bin", sanitizeFileName(".."))
        assertEquals("received.bin", sanitizeFileName("."))
        assertEquals("received.bin", sanitizeFileName(""))
    }

    @Test
    fun strips_control_characters_and_trims() {
        assertEquals("evilname.txt", sanitizeFileName("evil\u0000name.txt"))
        assertEquals("file.txt", sanitizeFileName("file.txt "))
    }

    @Test
    fun saved_path_keeps_actual_file_name() {
        assertEquals("big (2).bin", fileNameFromPath("ViShare/big (2).bin"))
        assertEquals("big (2).bin", fileNameFromPath("/storage/emulated/0/Download/ViShare/big (2).bin"))
        assertEquals("plain.bin", fileNameFromPath("plain.bin"))
    }
}
