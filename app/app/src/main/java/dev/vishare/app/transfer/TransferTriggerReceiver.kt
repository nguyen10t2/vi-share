package dev.vishare.app.transfer

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Base64
import android.util.Log

/** adb-facing controls cho luồng transfer headless (không cần UI). */
class TransferTriggerReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val runner = TransferRunner.get(context).also { it.start() }
        when (intent.action) {
            ACTION_HOST -> runner.host()
            ACTION_LAN_HOST -> runner.hostLan()
            ACTION_CLIENT, ACTION_LAN_CLIENT -> {
                val payload = intent.getStringExtra(EXTRA_PAYLOAD_B64)?.let {
                    String(Base64.decode(it, Base64.DEFAULT))
                } ?: intent.getStringExtra(EXTRA_PAYLOAD)
                if (payload.isNullOrEmpty()) {
                    Log.i(TAG, "$intent: missing '$EXTRA_PAYLOAD_B64'")
                    return
                }
                if (intent.action == ACTION_LAN_CLIENT) runner.clientLan(payload) else runner.client(payload)
            }
            ACTION_RESET -> runner.reset()
            ACTION_SEND_FILE -> runner.setSendFileName(intent.getStringExtra("name"))
            ACTION_REJECT_FILE -> runner.rejectIncoming()
            // Pairing tự confirm trong accept/connect — action này chỉ dùng để gửi/nhận file mẫu (adb test).
            ACTION_CONFIRM -> runner.autoTransfer()
            ACTION_STOP -> runner.stop()
            else -> Log.i(TAG, "unknown action=${intent.action}")
        }
    }

    private companion object {
        const val TAG = "ViShareTrigger"
        const val ACTION_HOST = "dev.vishare.app.transfer.HOST"
        const val ACTION_LAN_HOST = "dev.vishare.app.transfer.LAN_HOST"
        const val ACTION_LAN_CLIENT = "dev.vishare.app.transfer.LAN_CLIENT"
        const val ACTION_CLIENT = "dev.vishare.app.transfer.CLIENT"
        const val ACTION_RESET = "dev.vishare.app.transfer.RESET"
        const val ACTION_SEND_FILE = "dev.vishare.app.transfer.SEND_FILE"
        const val ACTION_REJECT_FILE = "dev.vishare.app.transfer.REJECT_FILE"
        const val ACTION_CONFIRM = "dev.vishare.app.transfer.CONFIRM"
        const val ACTION_STOP = "dev.vishare.app.transfer.STOP"
        const val EXTRA_PAYLOAD = "payload"
        const val EXTRA_PAYLOAD_B64 = "payload_b64"
    }
}
