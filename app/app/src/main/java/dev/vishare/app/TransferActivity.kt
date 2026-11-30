package dev.vishare.app

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.ViewModelProvider
import dev.vishare.app.transfer.TransferViewModel
import dev.vishare.app.ui.Strings
import dev.vishare.app.ui.TransferScreen
import dev.vishare.app.ui.theme.ViShareTheme

/**
 * Shell của app — chỉ dựng ViewModel + render [TransferScreen].
 * Logic nằm ở [TransferViewModel], UI ở `dev.vishare.app.ui`.
 */
class TransferActivity : ComponentActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val viewModel = ViewModelProvider(this)[TransferViewModel::class.java]
        setContent {
            val state by viewModel.state.collectAsState()
            val settings by viewModel.uiSettings.collectAsState()
            val permissionLauncher = rememberLauncherForActivityResult(
                ActivityResultContracts.RequestMultiplePermissions(),
            ) {}
            // Quay lại từ nền: phục hồi luồng đang dở (QR/connect) mà không cần đóng app.
            DisposableEffect(Unit) {
                val observer = LifecycleEventObserver { _, event ->
                    if (event == Lifecycle.Event.ON_RESUME) viewModel.onForeground()
                }
                lifecycle.addObserver(observer)
                onDispose { lifecycle.removeObserver(observer) }
            }
            // Xin quyền khi mở app: P2P cần NEARBY_WIFI_DEVICES (13+) / ACCESS_FINE_LOCATION,
            // quét QR cần CAMERA. Thiếu quyền thì createGroup/scan sẽ fail.
            LaunchedEffect(Unit) {
                val missing = requiredPermissions().filter {
                    ContextCompat.checkSelfPermission(this@TransferActivity, it) != PackageManager.PERMISSION_GRANTED
                }
                if (missing.isNotEmpty()) permissionLauncher.launch(missing.toTypedArray())
            }
            ViShareTheme(themeMode = settings.themeMode) {
                TransferScreen(
                    state = state,
                    strings = Strings.of(settings.language),
                    settings = settings,
                    actions = viewModel,
                )
            }
        }
    }

    private fun requiredPermissions(): List<String> = buildList {
        if (Build.VERSION.SDK_INT >= 33) {
            add(Manifest.permission.NEARBY_WIFI_DEVICES)
        } else {
            add(Manifest.permission.ACCESS_FINE_LOCATION)
            // Android 12+ yêu cầu xin cả FINE + COARSE cùng nhau.
            add(Manifest.permission.ACCESS_COARSE_LOCATION)
        }
        add(Manifest.permission.CAMERA)
    }
}
