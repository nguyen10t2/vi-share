package dev.vishare.app.smoke

import android.net.Network
import android.os.ParcelFileDescriptor
import android.util.Log
import java.net.DatagramSocket
import java.net.InetSocketAddress

/**
 * Chuẩn bị socket UDP cho FD handover (PoC P2 — `docs/todos/p2-fd-pipeline.md` §3).
 *
 * Quy tắc ownership (đã xác minh bằng source AOSP + đo fd trên thiết bị):
 * `ParcelFileDescriptor.fromDatagramSocket()` giữ **một dup** của fd socket
 * ("holds a dup of the original FileDescriptor... you must still close the
 * DatagramSocket") — nên sau `detachFd()` Kotlin **phải close socket** (fd gốc);
 * fd Rust nhận là dup riêng, không bị ảnh hưởng.
 */
object FdHandover {
    private const val TAG = "FdHandover"

    /** Địa chỉ bind "tất cả interface" — đúng cơ chế unbound đã pass Test1 P1. */
    const val BIND_ANY = "0.0.0.0"

    /** Kết quả handover: fd bàn giao cho Rust + địa chỉ bind để log. */
    data class Handover(val fd: Int, val localAddr: String)

    /**
     * Socket server: bind đúng địa chỉ P2P + port.
     * (Kết luận P1: bind địa chỉ P2P chỉ ổn cho phía nhận; phía client dùng [clientSocket].)
     */
    fun serverSocket(bindAddress: String?, port: Int): DatagramSocket =
        DatagramSocket(InetSocketAddress(bindAddress ?: BIND_ANY, port))

    /** Socket client auto-bind — đúng cơ chế unbound đã pass Test1 P1. */
    fun clientSocket(): DatagramSocket = DatagramSocket()

    /** Thử `Network.bindSocket` — kết luận P1: không có P2P Network, trả trạng thái để log. */
    fun tryBindP2pNetwork(network: Network?, socket: DatagramSocket): String {
        if (network == null) return "bindSocket: no matching P2P Network (kỳ vọng theo P1)"
        // PFD là dup của fd socket: bindSocket vẫn tác động tới socket chung; đóng PFD an toàn.
        ParcelFileDescriptor.fromDatagramSocket(socket).use { pfd ->
            return try {
                network.bindSocket(pfd.fileDescriptor)
                "bindSocket: success"
            } catch (error: Exception) {
                "bindSocket: error=${error.javaClass.simpleName}:${error.message}"
            }
        }
    }

    /** `detachFd()` — giao Rust quyền sở hữu dup; close socket Java (fd gốc) ngay sau đó. */
    fun detach(socket: DatagramSocket): Handover {
        val localAddr = formatSocketAddr(socket.localAddress.hostAddress, socket.localPort)
        val fd = ParcelFileDescriptor.fromDatagramSocket(socket).detachFd()
        socket.close() // fd gốc phía Java — close an toàn vì Rust giữ dup riêng (AOSP)
        Log.i(TAG, "detached fd=$fd local=$localAddr — Java socket closed, Rust owns the dup")
        return Handover(fd, localAddr)
    }

    /** Định dạng `host:port` đúng chuẩn — IPv6 wildcard `::` phải thành `[::]:port`. */
    private fun formatSocketAddr(host: String?, port: Int): String {
        val address = host.orEmpty()
        return if (address.contains(':')) "[$address]:$port" else "$address:$port"
    }
}
