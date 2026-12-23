package com.secretvault.app.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository

/**
 * Screen 14 of 17: Synchronization. SecretVault has no automatic cloud sync and
 * no remote gateway. Data moves deliberately through encrypted backup files or
 * validated Starter Vault ZIP imports.
 */
@Composable
fun SynchronizationScreen(
    repo: VaultRepository,
    onBack: () -> Unit,
    onOpenBrowser: () -> Unit,
    onOpenBackup: () -> Unit,
) {
    SvScaffold(title = "Synchronization", subtitle = "Manual, local, encrypted · no cloud account", onBack = onBack) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        ) {
            GlassCard(accent = Mint) {
                Text("Local-only by design", style = MaterialTheme.typography.titleLarge)
                Spacer(Modifier.height(4.dp))
                Text(
                    "There is no automatic cloud sync, Cloudflare gateway, remote MCP hosting or hidden device backup in this build. Your encrypted vault stays in app-private storage on this phone. You control every transfer using the tools below.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(8.dp))
            StarterImportPanel(
                repo = repo,
                onImported = { },
                onOpenBrowser = onOpenBrowser,
            )
            Spacer(Modifier.height(8.dp))
            SectionTitle("Encrypted backup & restore")
            GlassCard(accent = Violet) {
                Text("Portable, passphrase-protected backups", style = MaterialTheme.typography.titleMedium)
                Spacer(Modifier.height(4.dp))
                Text(
                    "Export your vault as an Argon2id + XChaCha20-Poly1305 encrypted backup file and share/save it yourself. Import restores into this vault with conflict handling. Nothing is uploaded automatically.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(8.dp))
                PrimaryButton("Open backup & restore", Modifier.fillMaxWidth(), onClick = onOpenBackup)
            }
            Spacer(Modifier.height(8.dp))
            SectionTitle("Local MCP is separate")
            GlassCard(accent = Cyan) {
                Text(
                    "MCP gives AI clients on your phone access to the live vault. It is not a synchronization service and never uploads data to a SecretVault server. Start or stop it from AI connections.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}
