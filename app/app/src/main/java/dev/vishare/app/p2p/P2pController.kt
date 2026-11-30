package dev.vishare.app.p2p

import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pInfo
import android.net.wifi.p2p.WifiP2pManager
import android.os.Build
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface

/**
 * Điều khiển Wi-Fi Direct cho PoC: tạo nhóm (máy A), quét/kết nối (máy B),
 * theo dõi địa chỉ P2P của cả 2 phía (`docs/todos/p1-network-binding.md` §2).
 *
 * Quyền NEARBY_WIFI_DEVICES / ACCESS_FINE_LOCATION được xin lúc mở app ở
 * `TransferActivity` — mọi lệnh P2P ở đây chỉ chạy sau khi đã có quyền.
 */
@SuppressLint("MissingPermission")
class P2pController(
    private val context: Context,
    private val log: (String) -> Unit,
) {
    /** Headless transfer hooks — set by TransferRunner; MainActivity không cần. */
    var onGroupFormed: (() -> Unit)? = null
    var onConnected: (() -> Unit)? = null
    private val manager = context.getSystemService(Context.WIFI_P2P_SERVICE) as WifiP2pManager
    private var channel: WifiP2pManager.Channel? = null
    private var isRegistered = false

    /** Tạo (lại) channel + tự phục hồi khi framework ngắt (app nền / tiết kiệm pin). */
    private fun initChannel() {
        channel = manager.initialize(context, context.mainLooper, object : WifiP2pManager.ChannelListener {
            override fun onChannelDisconnected() {
                // Channel chết → gọi createGroup/connect sẽ không có callback (quay vô hạn).
                // Tạo lại ngay để lần host/connect sau chạy được.
                if (isRegistered) initChannel()
            }
        })
    }

    /** Địa chỉ P2P của máy này trên interface p2p (GO hoặc client). */
    var localP2pAddress: InetAddress? = null
        private set

    /** Địa chỉ GO — đích gửi của client. */
    var targetAddress: InetAddress? = null
        private set

    /** Tên interface p2p (vd `p2p-p2p0-0`) từ `WifiP2pGroup`. */
    var p2pInterfaceName: String? = null
        private set

    private val connectionReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action != WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION) return
            manager.requestConnectionInfo(channel) { info ->
                log(
                    "Connection: formed=${info.groupFormed}, GO=${info.isGroupOwner}," +
                        " address=${info.groupOwnerAddress?.hostAddress}",
                )
                if (info.groupFormed) {
                    refreshP2pAddress(info)
                    // Nhóm hình thành là lúc duy nhất biết chắc — hỏi ngay sau connect() sẽ
                    // trả formed=false (đua), nên đây mới là tín hiệu đáng tin.
                    onConnected?.invoke()
                }
            }
        }
    }

    fun register() {
        if (isRegistered) return
        isRegistered = true
        initChannel()
        val filter = IntentFilter(WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION)
        if (Build.VERSION.SDK_INT >= 33) {
            context.registerReceiver(connectionReceiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            context.registerReceiver(connectionReceiver, filter)
        }
    }

    fun unregister() {
        isRegistered = false
        context.unregisterReceiver(connectionReceiver)
        channel?.let { manager.stopPeerDiscovery(it, null) }
    }

    /** A: tạo nhóm autonomous (A làm GO). */
    fun createGroup() {
        manager.createGroup(channel, listener("createGroup"))
    }

    fun removeGroup() {
        manager.removeGroup(channel, listener("removeGroup"))
    }

    /** B: quét peer đầu tiên và kết nối. */
    fun discoverPeers() {
        manager.discoverPeers(channel, object : WifiP2pManager.ActionListener {
            override fun onSuccess() {
                log("discoverPeers: success")
                manager.requestPeers(channel) { peers ->
                    log("Peers: ${peers.deviceList.size}")
                    peers.deviceList.firstOrNull()?.let { device ->
                        log("Peer: ${device.deviceName} ${device.deviceAddress}")
                        val config = WifiP2pConfig().apply { deviceAddress = device.deviceAddress }
                        manager.connect(channel, config, object : WifiP2pManager.ActionListener {
                            override fun onSuccess() {
                                log("connect: success")
                                manager.requestConnectionInfo(channel) { info ->
                                    log(
                                        "Connection (fallback): formed=${info.groupFormed}," +
                                            " GO=${info.isGroupOwner}," +
                                            " address=${info.groupOwnerAddress?.hostAddress}",
                                    )
                                    if (info.groupFormed) refreshP2pAddress(info)
                                }
                            }

                            override fun onFailure(reason: Int) {
                                log("connect: failed=$reason")
                            }
                        })
                    }
                }
            }

            override fun onFailure(reason: Int) {
                log("discoverPeers: failed=$reason")
            }
        })
    }

    /** B join thẳng vào group đã biết SSID/passphrase (API 29+) — dự phòng khi discovery OEM chặn. */
    fun joinByCredentials(ssid: String, passphrase: String) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            return log("joinByCredentials: cần Android 10+")
        }
        val config = WifiP2pConfig.Builder()
            .setNetworkName(ssid)
            .setPassphrase(passphrase)
            .build()
        manager.connect(channel, config, listener("joinByCredentials"))
    }

    /** A: trả SSID/passphrase group hiện tại để máy B join-by-credentials. */
    fun requestGroupCredentials(onResult: (String, String) -> Unit) {
        manager.requestGroupInfo(channel) { group ->
            if (group == null) return@requestGroupInfo // chưa có group — bỏ qua
            val ssid = group.networkName
            val passphrase = group.passphrase
            if (!ssid.isNullOrEmpty() && !passphrase.isNullOrEmpty()) onResult(ssid, passphrase)
        }
    }

    /** `Network` object ứng với interface P2P — kết luận P1: thường không tồn tại. */
    fun findP2pNetwork(): Network? {
        val cm = connectivityManager()
        return cm.allNetworks.firstOrNull {
            cm.getLinkProperties(it)?.interfaceName == p2pInterfaceName
        }
    }

    /** P1 §3: in toàn bộ `Network` objects — đối chiếu interface P2P có hiện không. */
    fun inventoryNetworks() {
        val cm = connectivityManager()
        log("All networks:")
        cm.allNetworks.forEach { network ->
            log(
                "network=${network.networkHandle} iface=${cm.getLinkProperties(network)?.interfaceName} " +
                    "caps=${cm.getNetworkCapabilities(network)}",
            )
        }
    }

    private fun refreshP2pAddress(info: WifiP2pInfo) {
        manager.requestGroupInfo(channel) { group ->
            if (group == null) return@requestGroupInfo
            log("P2P iface=${group.`interface`}")
            p2pInterfaceName = group.`interface`
            val fromInterface = firstIpv4(group.`interface`)
            // Máy chủ (GO): groupOwnerAddress là địa chỉ của chính máy này, framework set
            // sẵn khi nhóm hình thành — không đua như soi NetworkInterface ngay lúc đó
            // (trước đây local=null → hostSession bỏ qua → không sinh được QR).
            localP2pAddress =
                if (info.isGroupOwner) info.groupOwnerAddress ?: fromInterface else fromInterface
            if (info.isGroupOwner) {
                log("GO local address=${localP2pAddress?.hostAddress}")
                onGroupFormed?.invoke()
            } else {
                targetAddress = info.groupOwnerAddress
                log("Client GO address=${info.groupOwnerAddress?.hostAddress}")
                onConnected?.invoke()
            }
            inventoryNetworks()
        }
    }

    /** IPv4 đầu tiên của interface (null nếu chưa có / interface chưa lên). */
    private fun firstIpv4(ifaceName: String?): Inet4Address? {
        val iface = ifaceName?.let { NetworkInterface.getByName(it) } ?: return null
        val addresses = iface.inetAddresses
        while (addresses.hasMoreElements()) {
            val address = addresses.nextElement()
            if (address is Inet4Address) return address
        }
        return null
    }

    private fun connectivityManager() =
        context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager

    private fun listener(action: String) = object : WifiP2pManager.ActionListener {
        override fun onSuccess() {
            log("$action: success")
        }

        override fun onFailure(reason: Int) {
            log("$action: failed=$reason")
        }
    }
}
