package dev.vishare.app.transfer

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import dev.vishare.app.R

/**
 * Giữ transfer sống khi tắt màn hình / P2P idle ~150s (`docs/todos/p4-survival.md`).
 *
 * FGS `connectedDevice` + `WifiLock(WIFI_MODE_FULL_HIGH_PERF)` + partial wake lock;
 * QUIC keep-alive 10s nằm ở `vishare-core/transport/config.rs`.
 */
class TransferForegroundService : Service() {

    private var wifiLock: WifiManager.WifiLock? = null
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopSelf()
            return START_NOT_STICKY
        }
        startForeground(NOTIFICATION_ID, notification())
        acquireLocks()
        return START_NOT_STICKY
    }

    private fun acquireLocks() {
        if (wifiLock == null) {
            val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
            wifiLock = wifi.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, TAG).also {
                it.acquire()
            }
        }
        if (wakeLock == null) {
            val power = applicationContext.getSystemService(Context.POWER_SERVICE) as PowerManager
            wakeLock = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, TAG).also {
                it.setReferenceCounted(false)
                it.acquire(TRANSFER_TIMEOUT_MS)
            }
        }
    }

    private fun notification(): Notification {
        val manager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            manager.createNotificationChannel(
                NotificationChannel(CHANNEL_ID, "ViShare", NotificationManager.IMPORTANCE_LOW),
            )
        }
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_transfer)
            .setContentTitle("ViShare")
            .setContentText(getString(R.string.notification_transfer))
            .setOngoing(true)
            .build()
    }

    override fun onDestroy() {
        wifiLock?.takeIf { it.isHeld }?.release()
        wakeLock?.takeIf { it.isHeld }?.release()
        wifiLock = null
        wakeLock = null
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val TAG = "ViShareTransfer"
        private const val CHANNEL_ID = "vishare_transfer"
        private const val NOTIFICATION_ID = 1
        private const val TRANSFER_TIMEOUT_MS = 30L * 60 * 1000
        private const val ACTION_STOP = "dev.vishare.app.transfer.STOP_SERVICE"

        fun start(context: Context) {
            val intent = Intent(context, TransferForegroundService::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun stop(context: Context) {
            context.startService(
                Intent(context, TransferForegroundService::class.java).setAction(ACTION_STOP),
            )
        }
    }
}
