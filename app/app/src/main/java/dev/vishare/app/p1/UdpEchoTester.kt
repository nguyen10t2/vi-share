package dev.vishare.app.p1

import android.os.ParcelFileDescriptor
import dev.vishare.app.TestConfig
import dev.vishare.app.p2p.P2pController
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/**
 * PoC P1 — UDP echo tests qua Wi-Fi Direct (`docs/todos/p1-network-binding.md` §4).
 * Giữ nguyên hành vi đã ra số liệu: Test1 unbound, Test2 bind địa chỉ P2P, Test3 `network.bindSocket`.
 */
class UdpEchoTester(
    private val p2p: P2pController,
    private val log: (String) -> Unit,
) {
    private val executor = Executors.newSingleThreadExecutor()

    fun shutdown() {
        executor.shutdownNow()
    }

    /** A: echo receiver 20 gói trên (ipP2p, [TestConfig.UDP_PORT]). */
    fun startReceiver() {
        executor.execute {
            try {
                val bindAddress = p2p.localP2pAddress ?: InetAddress.getByName(BIND_ANY)
                val socket = DatagramSocket(InetSocketAddress(bindAddress, TestConfig.UDP_PORT))
                socket.reuseAddress = true
                log("UDP receiver listening on ${socket.localAddress.hostAddress}:${TestConfig.UDP_PORT}")
                repeat(ECHO_PACKET_COUNT) {
                    val packet = DatagramPacket(ByteArray(PACKET_SIZE), PACKET_SIZE)
                    socket.soTimeout = RECEIVE_TIMEOUT_MS
                    try {
                        socket.receive(packet)
                        log("UDP echo receive=${packet.length} from=${packet.address.hostAddress}:${packet.port}")
                        socket.send(DatagramPacket(packet.data, packet.length, packet.address, packet.port))
                    } catch (timeout: java.net.SocketTimeoutException) {
                        return@repeat
                    }
                }
                socket.close()
            } catch (error: Exception) {
                log("UDP receiver error=${error.javaClass.simpleName}:${error.message}")
            }
        }
    }

    /** B: chạy 3 kịch bản egress của P1 §4. */
    fun runTests() {
        executor.execute {
            val target = p2p.targetAddress
            log("UDP target=${target?.hostAddress}, local=${p2p.localP2pAddress?.hostAddress}")
            if (target == null) {
                log("UDP: target unknown; run after client connects")
                return@execute
            }
            testScenario("Test1-unbound", target, null)
            testScenario("Test2-bind-address", target, p2p.localP2pAddress)
            testScenario("Test3-network-bind", target, p2p.localP2pAddress)
        }
    }

    private fun testScenario(name: String, target: InetAddress, local: InetAddress?) {
        var socket: DatagramSocket? = null
        var fd: ParcelFileDescriptor? = null
        try {
            socket = if (local != null) {
                DatagramSocket(InetSocketAddress(local, 0))
            } else {
                DatagramSocket()
            }
            if (name == "Test3-network-bind") {
                val network = p2p.findP2pNetwork()
                if (network != null) {
                    fd = ParcelFileDescriptor.fromDatagramSocket(socket)
                    network.bindSocket(fd.fileDescriptor)
                    log("$name: Network.bindSocket success iface=${p2p.p2pInterfaceName}")
                } else {
                    log("$name: no matching P2P Network iface=${p2p.p2pInterfaceName}")
                }
            }

            var ack = 0
            val receiver = thread(start = true, isDaemon = true) {
                try {
                    socket!!.soTimeout = ECHO_TIMEOUT_MS
                    repeat(ECHO_PACKET_COUNT) {
                        val packet = DatagramPacket(ByteArray(PACKET_SIZE), PACKET_SIZE)
                        socket!!.receive(packet)
                        ack++
                    }
                } catch (_: Exception) {
                }
            }
            repeat(ECHO_PACKET_COUNT) { i ->
                val bytes = "P$i".toByteArray()
                socket.send(DatagramPacket(bytes, bytes.size, target, TestConfig.UDP_PORT))
                Thread.sleep(SEND_INTERVAL_MS)
            }
            receiver.join(RECEIVER_JOIN_MS)
            log("$name: sent=$ECHO_PACKET_COUNT echo=$ack localPort=${socket.localPort}")
        } catch (error: Exception) {
            log("$name: error=${error.javaClass.simpleName}:${error.message}")
        } finally {
            socket?.close()
            fd?.close()
        }
    }

    private companion object {
        const val BIND_ANY = "0.0.0.0"
        const val ECHO_PACKET_COUNT = 20
        const val PACKET_SIZE = 32
        const val RECEIVE_TIMEOUT_MS = 1000
        const val ECHO_TIMEOUT_MS = 2000
        const val SEND_INTERVAL_MS = 50L
        const val RECEIVER_JOIN_MS = 3000L
    }
}
