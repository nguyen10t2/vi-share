package dev.vishare.app.ui

import org.junit.Assert.assertEquals
import org.junit.Test

/** Ranh giới đổi đơn vị: B → KB → MB → GB, tối đa 3 chữ số thập phân. */
class FormatTest {
    @Test fun `duoi 1KB thi hien B`() {
        assertEquals("0 B", formatSize(0))
        assertEquals("512 B", formatSize(512))
        assertEquals("1023 B", formatSize(1023))
    }

    @Test fun `duoi 1MB thi hien KB`() {
        assertEquals("1 KB", formatSize(1024))
        assertEquals("15.625 KB", formatSize(16_000))
        assertEquals("1023.999 KB", formatSize(1_048_575))
    }

    @Test fun `duoi 1GB thi hien MB`() {
        assertEquals("1 MB", formatSize(1_048_576))
        assertEquals("20 MB", formatSize(20_971_520))
    }

    @Test fun `tu 1GB tro len thi hien GB`() {
        assertEquals("1 GB", formatSize(1_073_741_824))
        assertEquals("2 GB", formatSize(2_147_483_648L))
    }

    @Test fun `gia tri am khong crash`() {
        assertEquals("—", formatSize(-1))
    }

    @Test fun `toc do kem don vi tren giay`() {
        assertEquals("3.2 MB/s", formatSpeed(3_355_443))
    }

    @Test fun `thoi gian truyen`() {
        assertEquals("250 ms", formatDuration(250))
        assertEquals("1.25 s", formatDuration(1_250))
        assertEquals("1m 5s", formatDuration(65_000))
        assertEquals("—", formatDuration(-1))
    }
}
