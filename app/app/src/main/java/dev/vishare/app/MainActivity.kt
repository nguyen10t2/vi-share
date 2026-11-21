package dev.vishare.app

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.util.Log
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
import dev.vishare.app.p1.UdpEchoTester
import dev.vishare.app.p2p.P2pController
import dev.vishare.app.smoke.QuicSmokeRunner
import dev.vishare.app.ui.theme.ViShareTheme

/** Màn hình PoC — điều phối P1 (UDP echo) và P2/P3 (QUIC + SAS); logic nằm ở các class con. */
class MainActivity : ComponentActivity() {
    private val log = mutableStateOf("")
    private val p2p by lazy { P2pController(this) { appendLog(it) } }
    private val udpTester by lazy { UdpEchoTester(p2p) { appendLog(it) } }
    private val smokeRunner by lazy { QuicSmokeRunner { appendLog(it) } }

    private val permissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            appendLog("Permissions: $it")
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        p2p.register()

        setContent {
            ViShareTheme {
                Scaffold(modifier = Modifier.fillMaxSize()) { innerPadding ->
                    Column(
                        modifier = Modifier.fillMaxSize().padding(innerPadding).padding(16.dp)
                            .verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        Button(onClick = { requestPermissions() }) { Text("Xin quyen") }
                        Button(onClick = { p2p.inventoryNetworks() }) { Text("Inventory networks") }
                        Button(onClick = { udpTester.startReceiver() }) { Text("A: start UDP receiver") }
                        Button(onClick = { p2p.createGroup() }) { Text("A: create P2P group") }
                        Button(onClick = { p2p.removeGroup() }) { Text("Remove P2P group") }
                        Button(onClick = { p2p.discoverPeers() }) { Text("B: discover/connect") }
                        Button(onClick = { udpTester.runTests() }) { Text("Run UDP P1 tests") }
                        Button(onClick = { startQuicServer() }) { Text("P2: QUIC server (GO)") }
                        Button(onClick = { startQuicClient() }) { Text("P2: QUIC client -> GO") }
                        Button(onClick = { smokeRunner.sasAndStop() }) { Text("P2: SAS + stop") }
                        Text(log.value)
                    }
                }
            }
        }
        requestPermissions()
    }

    override fun onDestroy() {
        p2p.unregister()
        udpTester.shutdown()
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

    private fun startQuicServer() {
        smokeRunner.runServer(
            p2p.localP2pAddress?.hostAddress,
            TestConfig.UDP_PORT,
            p2p.findP2pNetwork(),
            TestConfig.ACCEPT_TIMEOUT_SEC,
        )
    }

    private fun startQuicClient() {
        smokeRunner.runClient(
            p2p.targetAddress?.hostAddress,
            TestConfig.UDP_PORT,
            p2p.findP2pNetwork(),
        )
    }

    private fun appendLog(message: String) {
        Log.i(LOG_TAG, message)
        runOnUiThread { log.value = (log.value + "\n" + message).takeLast(12000) }
    }

    private companion object {
        const val LOG_TAG = "ViShareApp"
    }
}
