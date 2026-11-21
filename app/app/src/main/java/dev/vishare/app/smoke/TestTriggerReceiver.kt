package dev.vishare.app.smoke

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import dev.vishare.app.TestConfig

/**
 * Trigger smoke test từ ngoài qua `am broadcast` — PoC phải lặp nhiều vòng
 * không phụ thuộc bấm nút (một số OEM chặn `adb shell input`).
 *
 * - `dev.vishare.app.smoke.START_SERVER` — server trên máy GO (bind wildcard)
 * - `dev.vishare.app.smoke.START_CLIENT` + extra `host` — client kết nối tới GO
 * - `dev.vishare.app.smoke.SAS_STOP` — tính SAS rồi đóng endpoint
 *
 * shortcut: receiver exported để adb shell gửi được — chỉ cho bản debug PoC, gỡ trước release.
 */
class TestTriggerReceiver : BroadcastReceiver() {

    override fun onReceive(context: Context, intent: Intent) {
        val runner = QuicSmokeRunner { Log.i(TAG, it) }
        when (intent.action) {
            ACTION_START_SERVER ->
                runner.runServer(
                    bindAddress = null, // wildcard — P1 Test1 chứng minh receive qua P2P OK
                    port = TestConfig.UDP_PORT,
                    p2pNetwork = null,
                    acceptTimeoutSec = TestConfig.ACCEPT_TIMEOUT_SEC,
                )

            ACTION_START_CLIENT -> {
                val host = intent.getStringExtra(EXTRA_HOST)
                if (host == null) {
                    Log.i(TAG, "START_CLIENT: missing extra '$EXTRA_HOST'")
                    return
                }
                runner.runClient(host, TestConfig.UDP_PORT, p2pNetwork = null)
            }

            ACTION_SAS_STOP -> runner.sasAndStop()

            else -> Log.i(TAG, "unknown action=${intent.action}")
        }
    }

    private companion object {
        const val TAG = "TestTrigger"
        const val ACTION_START_SERVER = "dev.vishare.app.smoke.START_SERVER"
        const val ACTION_START_CLIENT = "dev.vishare.app.smoke.START_CLIENT"
        const val ACTION_SAS_STOP = "dev.vishare.app.smoke.SAS_STOP"
        const val EXTRA_HOST = "host"
    }
}
