package dev.vishare.app

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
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
            ViShareTheme(themeMode = settings.themeMode) {
                TransferScreen(
                    state = state,
                    strings = Strings.of(settings.language),
                    settings = settings,
                    actions = viewModel,
                    onOpenPoc = { startActivity(Intent(this, MainActivity::class.java)) },
                )
            }
        }
    }
}
