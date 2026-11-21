package dev.vishare.app.smoke

import android.net.Network
import android.util.Log
import java.io.File
import java.net.DatagramSocket
import java.util.concurrent.Executors

/**
 * Luồng smoke test P2/P3 trên thiết bị: socket → FD handover → QUIC handshake → SAS → stop.
 * Mọi trạng thái trả về từ Rust được log nguyên văn (P2 §2: "Log rõ").
 */
class QuicSmokeRunner(private val log: (String) -> Unit) {

    // Cached pool: stop/SAS không bị xếp hàng sau accept đang block (accept có thể tới 120s).
    private val executor = Executors.newCachedThreadPool()

    /** Server: bind (ipP2p, port) → handover → accept 1 kết nối. */
    fun runServer(bindAddress: String?, port: Int, p2pNetwork: Network?, acceptTimeoutSec: Long) {
        runFlow("server", bindAddress, port, p2pNetwork) {
            log("accept: waiting for peer (timeout ${acceptTimeoutSec}s)")
            log("accept: ${QuicSmoke.accept(acceptTimeoutSec)}")
        }
    }

    /** Client: auto-bind → handover → connect tới GO. */
    fun runClient(targetAddress: String?, port: Int, p2pNetwork: Network?) {
        val remote = "${targetAddress ?: FdHandover.BIND_ANY}:$port"
        runFlow("client", null, port, p2pNetwork) {
            log("connect: -> $remote")
            log("connect: ${QuicSmoke.connect(remote)}")
        }
    }

    /** P3: tính SAS từ connection hiện hành rồi đóng endpoint (kiểm tra fd trước/sau). */
    fun sasAndStop() {
        onExecutor {
            val sidHex = QuicSmoke.smokeSid.toHex()
            val nonceHex = QuicSmoke.smokeNonce.toHex()
            val before = openFdCount()
            try {
                log("sas(sid=$sidHex nonce=$nonceHex): ${QuicSmoke.sas(QuicSmoke.smokeSid, QuicSmoke.smokeNonce)}")
            } catch (error: Exception) {
                log("sas: error=${error.javaClass.simpleName}:${error.message}")
            }
            val afterSas = openFdCount()
            try {
                log("stop: ${QuicSmoke.stop()}")
            } catch (error: Exception) {
                log("stop: error=${error.javaClass.simpleName}:${error.message}")
            }
            val afterStop = openFdCount()
            log("fd count: before=$before afterSas=$afterSas afterStop=$afterStop")
        }
    }

    private fun runFlow(
        mode: String,
        bindAddress: String?,
        port: Int,
        p2pNetwork: Network?,
        afterStart: (FdHandover.Handover) -> Unit,
    ) {
        onExecutor {
            var socket: DatagramSocket? = null
            var handover: FdHandover.Handover? = null
            try {
                socket = if (mode == "server") {
                    FdHandover.serverSocket(bindAddress, port)
                } else {
                    FdHandover.clientSocket()
                }
                log("$mode: socket bound ${socket.localAddress.hostAddress}:${socket.localPort}")
                log("$mode: ${FdHandover.tryBindP2pNetwork(p2pNetwork, socket)}")

                handover = FdHandover.detach(socket)
                socket = null // quyền sở hữu đã sang Rust — không được close
                val started = QuicSmoke.start(handover.fd, handover.localAddr, mode == "server")
                log("$mode: $started")
                afterStart(handover)
            } catch (error: Exception) {
                log("$mode: error=${error.javaClass.simpleName}:${error.message}")
            } finally {
                socket?.close() // chỉ đóng nếu chưa detach (socket đã close trong detach)
                if (handover != null) log("$mode: fd giữ bởi Rust, đóng khi stop_endpoint")
            }
        }
    }

    private fun onExecutor(block: () -> Unit) {
        executor.execute {
            try {
                block()
            } catch (error: Exception) {
                Log.e(TAG, "smoke flow failed", error)
                log("smoke: error=${error.javaClass.simpleName}:${error.message}")
            }
        }
    }

    private fun openFdCount(): Int = File("/proc/self/fd").list()?.size ?: -1

    private fun ByteArray.toHex(): String = joinToString("") { "%02x".format(it) }

    private companion object {
        const val TAG = "QuicSmoke"
    }
}
