package dev.vishare.app.smoke

import uniffi.vishare_ffi.acceptOne
import uniffi.vishare_ffi.computeSas
import uniffi.vishare_ffi.connectTo
import uniffi.vishare_ffi.startEndpoint
import uniffi.vishare_ffi.stopEndpoint

/**
 * Bọc binding UniFFI (generated từ `libvishare_ffi.so`) + hằng số PoC.
 * Mọi hàm trả về chuỗi trạng thái từ Rust để log nguyên văn.
 */
object QuicSmoke {

    init {
        System.loadLibrary("vishare_ffi")
    }

    /**
     * sid/nonce PoC cố định để 2 máy build cùng context exporter và so SAS được.
     * shortcut: production sinh ngẫu nhiên kèm QR — `docs/pairing-protocol.md` §4.
     */
    val smokeSid: ByteArray = ByteArray(16) { it.toByte() }
    val smokeNonce: ByteArray = ByteArray(16) { (it + 100).toByte() }

    fun start(fd: Int, localAddr: String, serverMode: Boolean): String =
        startEndpoint(fd, localAddr, serverMode)

    fun connect(remoteAddr: String): String = connectTo(remoteAddr)

    fun accept(timeoutSecs: Long): String = acceptOne(timeoutSecs)

    fun sas(sid: ByteArray, nonce: ByteArray): String = computeSas(sid, nonce)

    fun stop(): String = stopEndpoint()
}
