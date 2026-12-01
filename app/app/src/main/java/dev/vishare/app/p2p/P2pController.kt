package dev.vishare.app.p2p

import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.wifi.WifiManager
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pInfo
import android.net.wifi.p2p.WifiP2pManager
import android.os.Build
import androidx.annotation.RequiresApi
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.security.SecureRandom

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

    /** A: tạo nhóm P2P. 6 GHz (API 36+) → 5 GHz cùng kênh STA → 5 GHz → AUTO → mặc định. */
    @SuppressLint("InlinedApi") // GROUP_OWNER_BAND_6GHZ chỉ có từ API 36
    fun createGroup(onFailure: () -> Unit = {}, isActive: () -> Boolean = { true }) {
        fun fail(message: String) {
            if (!isActive()) return
            log(message)
            onFailure()
        }

        fun createDefault() {
            if (!isActive()) return
            val active = channel ?: return fail("createGroup: chưa có channel")
            try {
                manager.createGroup(active, object : WifiP2pManager.ActionListener {
                    override fun onSuccess() {
                        if (isActive()) log("createGroup: success")
                    }

                    override fun onFailure(reason: Int) = fail("createGroup: failed=$reason")
                })
            } catch (error: SecurityException) {
                fail("createGroup: ${error.javaClass.simpleName}:${error.message}")
            }
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            // API < 29 không chọn được băng — hệ thống tự quyết.
            createDefault()
            return
        }
        val (ssid, passphrase) = randomGroupCredentials()
        fun tryFive() {
            createGroupWithBand(
                ssid,
                passphrase,
                WifiP2pConfig.GROUP_OWNER_BAND_5GHZ,
                isActive = isActive,
                onError = ::fail
            ) {
                log("createGroup: 5 GHz thất bại — thử AUTO")
                createGroupWithBand(
                    ssid,
                    passphrase,
                    WifiP2pConfig.GROUP_OWNER_BAND_AUTO,
                    isActive = isActive,
                    onError = ::fail
                ) {
                    log("createGroup: AUTO thất bại — dùng createGroup mặc định")
                    createDefault()
                }
            }
        }

        // Cùng kênh với STA tránh chạy 2 băng cùng lúc (đo được 9.9 → 25 MB/s).
        fun tryStaFrequency() {
            val frequency = staFrequencyMhz()
            if (frequency == null) return tryFive()
            createGroupWithBand(
                ssid, passphrase, WifiP2pConfig.GROUP_OWNER_BAND_5GHZ,
                onFailure = {
                    log("createGroup: kênh $frequency thất bại — thử băng 5 GHz")
                    tryFive()
                },
                frequencyMhz = frequency,
                isActive = isActive,
                onError = ::fail,
            )
        }
        if (Build.VERSION.SDK_INT >= 36) {
            createGroupWithBand(
                ssid,
                passphrase,
                WifiP2pConfig.GROUP_OWNER_BAND_6GHZ,
                isActive = isActive,
                onError = ::fail
            ) {
                log("createGroup: 6 GHz thất bại — thử kênh STA")
                tryStaFrequency()
            }
        } else tryStaFrequency()
    }

    /** Wi-Fi phải bật thì mới tạo được nhóm P2P (và vì thế mới có QR). */
    @SuppressLint("MissingPermission", "Deprecated")
    fun isWifiEnabled(): Boolean {
        val wifi = context.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        return wifi?.isWifiEnabled == true
    }

    /** Tần số Wi-Fi STA đang nối (MHz), chỉ nhận dải 5 GHz. */
    @SuppressLint("MissingPermission", "Deprecated")
    private fun staFrequencyMhz(): Int? = try {
        val wifi = context.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        val frequency = wifi?.connectionInfo?.frequency ?: -1
        frequency.takeIf { it in 4900..5925 }
    } catch (_: Exception) {
        null
    }

    /** `createGroup` có SSID/pass tự sinh; chọn frequency hoặc band (Android cấm dùng cả hai). */
    @RequiresApi(Build.VERSION_CODES.Q)
    private fun createGroupWithBand(
        ssid: String,
        passphrase: String,
        band: Int,
        frequencyMhz: Int? = null,
        isActive: () -> Boolean,
        onError: (String) -> Unit,
        onFailure: () -> Unit,
    ) {
        if (!isActive()) return
        val builder = WifiP2pConfig.Builder()
            .setNetworkName(ssid)
            .setPassphrase(passphrase)
        if (frequencyMhz != null) builder.setGroupOperatingFrequency(frequencyMhz)
        else builder.setGroupOperatingBand(band)
        val config = builder.build()
        val active = channel ?: return onError("createGroup: chưa có channel")
        val label = frequencyMhz?.let { "freq=$it" } ?: "band=$band"
        try {
            manager.createGroup(active, config, object : WifiP2pManager.ActionListener {
                override fun onSuccess() {
                    if (isActive()) log("createGroup($label): success")
                }

                override fun onFailure(reason: Int) {
                    if (!isActive()) return
                    log("createGroup($label): failed=$reason")
                    onFailure()
                }
            })
        } catch (error: SecurityException) {
            onError("createGroup: ${error.javaClass.simpleName}:${error.message}")
        }
    }

    /** SSID/pass P2P hợp lệ (SSID bắt đầu `DIRECT-xy`, pass 8–63 ASCII). */
    private fun randomGroupCredentials(): Pair<String, String> {
        val random = SecureRandom()
        val alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"
        fun token(length: Int) = buildString {
            repeat(length) { append(alphabet[random.nextInt(alphabet.length)]) }
        }
        return "DIRECT-VS-${token(6)}" to token(16)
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

    /** B join thẳng vào group đã biết SSID/passphrase (API 29+) — dự phòng khi discovery OEM chặn.
     *  [onFailure] gọi khi cả băng chỉ định lẫn AUTO đều thất bại để UI báo lỗi. */
    fun joinByCredentials(
        ssid: String,
        passphrase: String,
        band: Int?,
        onFailure: () -> Unit = {},
    ) {
        val active = channel
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || active == null) {
            onFailure()
            return log("joinByCredentials: cần Android 10+ và channel")
        }
        val builder = WifiP2pConfig.Builder()
            .setNetworkName(ssid)
            .setPassphrase(passphrase)
        // Biết băng từ QR thì chỉ quét đúng băng — join nhanh, ít nhiễu.
        if (band != null) builder.setGroupOperatingBand(band)
        manager.connect(active, builder.build(), object : WifiP2pManager.ActionListener {
            override fun onSuccess() = log("joinByCredentials(band=${band ?: "auto"}): success")

            override fun onFailure(reason: Int) {
                log("joinByCredentials(band=${band ?: "auto"}): failed=$reason")
                // OEM từ chối tham số băng → thử lại để hệ thống tự quét mọi băng.
                if (band != null) {
                    log("joinByCredentials: thử lại AUTO")
                    joinByCredentials(ssid, passphrase, null, onFailure)
                } else {
                    onFailure()
                }
            }
        })
    }

    /** A: trả SSID/passphrase/tần số của group hiện tại; Rust suy ra băng cho QR. */
    fun requestGroupCredentials(onResult: (GroupInfo) -> Unit) {
        manager.requestGroupInfo(channel) { group ->
            if (group == null) return@requestGroupInfo // chưa có group — bỏ qua
            val ssid = group.networkName
            val passphrase = group.passphrase
            if (!ssid.isNullOrEmpty() && !passphrase.isNullOrEmpty()) {
                val frequency = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) group.frequency else 0
                log("group: ssid=$ssid freq=${frequency}MHz")
                onResult(GroupInfo(ssid, passphrase, frequency))
            }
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
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                log("P2P freq=${group.frequency}MHz")
            }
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

/** Nhóm P2P A đang phát: B join thẳng bằng ssid/pass; [frequencyMhz] để Rust suy ra băng. */
data class GroupInfo(val ssid: String, val passphrase: String, val frequencyMhz: Int)
