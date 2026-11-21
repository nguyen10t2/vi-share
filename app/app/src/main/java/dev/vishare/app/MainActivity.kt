package dev.vishare.app

import android.Manifest
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pManager
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import dev.vishare.app.ui.theme.ViShareTheme
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.NetworkInterface
import java.util.concurrent.Executors
import kotlin.concurrent.thread

class MainActivity : ComponentActivity() {
    private val manager by lazy { getSystemService(WIFI_P2P_SERVICE) as WifiP2pManager }
    private var channel: WifiP2pManager.Channel? = null
    private val executor = Executors.newSingleThreadExecutor()
    private val log = mutableStateOf("")
    private var targetAddress: InetAddress? = null
    private var localP2pAddress: InetAddress? = null
    private var p2pInterfaceName: String? = null

    private val permissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            appendLog("Permissions: $it")
        }

    private val p2pReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action != WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION) return
            manager.requestConnectionInfo(channel) { info ->
                appendLog("Connection: formed=${info.groupFormed}, GO=${info.isGroupOwner}, address=${info.groupOwnerAddress?.hostAddress}")
                if (info.groupFormed) refreshP2pAddress(info)
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        channel = manager.initialize(this, mainLooper, null)
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(
                p2pReceiver,
                IntentFilter(WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION),
                RECEIVER_NOT_EXPORTED
            )
        } else {
            registerReceiver(p2pReceiver, IntentFilter(WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION))
        }

        setContent {
            ViShareTheme {
                Scaffold(modifier = Modifier.fillMaxSize()) { innerPadding ->
                    Column(
                        modifier = Modifier.fillMaxSize().padding(innerPadding).padding(16.dp)
                            .verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        Button(onClick = { requestPermissions() }) { Text("Xin quyen") }
                        Button(onClick = { inventoryNetworks() }) { Text("Inventory networks") }
                        Button(onClick = { startUdpServer() }) { Text("A: start UDP receiver") }
                        Button(onClick = { createGroup() }) { Text("A: create P2P group") }
                        Button(onClick = { removeGroup() }) { Text("Remove P2P group") }
                        Button(onClick = { discoverPeers() }) { Text("B: discover/connect") }
                        Button(onClick = { runUdpTests() }) { Text("Run UDP P1 tests") }
                        Text(log.value)
                    }
                }
            }
        }
        requestPermissions()
    }

    override fun onDestroy() {
        unregisterReceiver(p2pReceiver)
        channel?.let { manager.stopPeerDiscovery(it, null) }
        executor.shutdownNow()
        super.onDestroy()
    }

    private fun requestPermissions() {
        val permissions = mutableListOf<String>()
        permissions += if (Build.VERSION.SDK_INT >= 33) {
            Manifest.permission.NEARBY_WIFI_DEVICES
        } else {
            Manifest.permission.ACCESS_FINE_LOCATION
        }
        val missing = permissions.filter {
            ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED
        }.distinct()
        if (missing.isNotEmpty()) permissionLauncher.launch(missing.toTypedArray())
    }

    private fun appendLog(message: String) {
        runOnUiThread { log.value = (log.value + "\n" + message).takeLast(12000) }
    }

    private fun createGroup() {
        manager.createGroup(channel, object : WifiP2pManager.ActionListener {
            override fun onSuccess() { appendLog("createGroup: success") }
            override fun onFailure(reason: Int) { appendLog("createGroup: failed=$reason") }
        })
    }

    private fun removeGroup() {
        manager.removeGroup(channel, object : WifiP2pManager.ActionListener {
            override fun onSuccess() { appendLog("removeGroup: success") }
            override fun onFailure(reason: Int) { appendLog("removeGroup: failed=$reason") }
        })
    }

    private fun discoverPeers() {
        manager.discoverPeers(channel, object : WifiP2pManager.ActionListener {
            override fun onSuccess() {
                appendLog("discoverPeers: success")
                manager.requestPeers(channel) { peers ->
                    appendLog("Peers: ${peers.deviceList.size}")
                    peers.deviceList.firstOrNull()?.let { device ->
                        appendLog("Peer: ${device.deviceName} ${device.deviceAddress}")
                        val config = WifiP2pConfig().apply { deviceAddress = device.deviceAddress }
                        manager.connect(channel, config, object : WifiP2pManager.ActionListener {
                            override fun onSuccess() {
                                appendLog("connect: success")
                                manager.requestConnectionInfo(channel) { info ->
                                    appendLog("Connection (fallback): formed=${info.groupFormed}, GO=${info.isGroupOwner}, address=${info.groupOwnerAddress?.hostAddress}")
                                    if (info.groupFormed) refreshP2pAddress(info)
                                }
                            }
                            override fun onFailure(reason: Int) { appendLog("connect: failed=$reason") }
                        })
                    }
                }
            }
            override fun onFailure(reason: Int) { appendLog("discoverPeers: failed=$reason") }
        })
    }

    private fun inventoryNetworks() {
        val cm = getSystemService(CONNECTIVITY_SERVICE) as ConnectivityManager
        appendLog("All networks:")
        cm.allNetworks.forEach { network ->
            appendLog(
                "network=${network.networkHandle} iface=${cm.getLinkProperties(network)?.interfaceName} " +
                    "caps=${cm.getNetworkCapabilities(network)}"
            )
        }
    }

    private fun refreshP2pAddress(info: android.net.wifi.p2p.WifiP2pInfo) {
        manager.requestGroupInfo(channel) { group ->
            appendLog("P2P iface=${group.`interface`}")
            p2pInterfaceName = group.`interface`
            val iface = NetworkInterface.getByName(group.`interface`)
            var local: Inet4Address? = null
            if (iface != null) {
                val addresses = iface.inetAddresses
                while (addresses.hasMoreElements()) {
                    val address = addresses.nextElement()
                    if (address is Inet4Address) {
                        local = address
                        break
                    }
                }
            }
            localP2pAddress = local
            if (info.isGroupOwner) appendLog("GO local address=${local?.hostAddress}")
            else {
                targetAddress = info.groupOwnerAddress
                appendLog("Client GO address=${info.groupOwnerAddress?.hostAddress}")
            }
            inventoryNetworks()
        }
    }

    private fun startUdpServer() {
        executor.execute {
            try {
                val bindAddress = localP2pAddress ?: InetAddress.getByName("0.0.0.0")
                val socket = DatagramSocket(InetSocketAddress(bindAddress, 45678))
                socket.reuseAddress = true
                appendLog("UDP receiver listening on ${socket.localAddress.hostAddress}:45678")
                repeat(20) {
                    val packet = DatagramPacket(ByteArray(32), 32)
                    socket.soTimeout = 1000
                    try {
                        socket.receive(packet)
                        appendLog("UDP echo receive=${packet.length} from=${packet.address.hostAddress}:${packet.port}")
                        socket.send(DatagramPacket(packet.data, packet.length, packet.address, packet.port))
                    } catch (timeout: java.net.SocketTimeoutException) {
                        return@repeat
                    }
                }
                socket.close()
            } catch (error: Exception) {
                appendLog("UDP receiver error=${error.javaClass.simpleName}:${error.message}")
            }
        }
    }

    private fun runUdpTests() {
        executor.execute {
            val target = targetAddress
            appendLog("UDP target=${target?.hostAddress}, local=${localP2pAddress?.hostAddress}")
            if (target == null) {
                appendLog("UDP: target unknown; run after client connects")
                return@execute
            }
            testUdp("Test1-unbound", target, null)
            testUdp("Test2-bind-address", target, localP2pAddress)
            testUdp("Test3-network-bind", target, localP2pAddress)
        }
    }

    private fun testUdp(name: String, target: InetAddress, local: InetAddress?) {
        var socket: DatagramSocket? = null
        var fd: ParcelFileDescriptor? = null
        try {
            socket = if (local != null) {
                DatagramSocket(InetSocketAddress(local, 0))
            } else {
                DatagramSocket()
            }
            if (name == "Test3-network-bind") {
                val cm = getSystemService(CONNECTIVITY_SERVICE) as ConnectivityManager
                val p2pInterface = p2pInterfaceName
                val network = cm.allNetworks.firstOrNull {
                    cm.getLinkProperties(it)?.interfaceName == p2pInterface
                }
                if (network != null) {
                    fd = ParcelFileDescriptor.fromDatagramSocket(socket)
                    network.bindSocket(fd.fileDescriptor)
                    appendLog("$name: Network.bindSocket success iface=$p2pInterface")
                } else appendLog("$name: no matching P2P Network iface=$p2pInterface")
            }

            var ack = 0
            val receiver = thread(start = true, isDaemon = true) {
                try {
                    socket!!.soTimeout = 2000
                    repeat(20) {
                        val packet = DatagramPacket(ByteArray(32), 32)
                        socket!!.receive(packet)
                        ack++
                    }
                } catch (_: Exception) {}
            }
            repeat(20) { i ->
                val bytes = "P$i".toByteArray()
                socket.send(DatagramPacket(bytes, bytes.size, target, 45678))
                Thread.sleep(50)
            }
            receiver.join(3000)
            appendLog("$name: sent=20 echo=$ack localPort=${socket.localPort}")
        } catch (error: Exception) {
            appendLog("$name: error=${error.javaClass.simpleName}:${error.message}")
        } finally {
            socket?.close()
            fd?.close()
        }
    }
}
