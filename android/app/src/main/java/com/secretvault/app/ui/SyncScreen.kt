package com.secretvault.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository

/**
 * Screen 14 of 17: Synchronization. Truthful label: SecretVault has no automatic
 * cloud sync and no remote gateway. Data moves deliberately through encrypted
 * backup files or validated Starter Vault ZIP imports.
 */
@Composable
fun SynchronizationScreen(
    repo: VaultRepository,
    onBack: () -> Unit,
    onOpenBrowser: () -> Unit,
    onOpenBackup: () -> Unit,
) {
    SvScaffold(
        title = "Synchronization",
        subtitle = "Manual, local, encrypted · no cloud account",
        onBack = onBack,
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
        ) {
            Box(modifier = Modifier.fillMaxWidth()) {
                HeroGlow(modifier = Modifier.size(170.dp).align(Alignment.TopEnd), color = Mint)
                GlassCard(accent = Mint, padding = 16.dp) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        LocalTransferIllustration(modifier = Modifier.size(104.dp))
                        Column(Modifier.weight(1f)) {
                            Pill("No cloud sync", Mint)
                            Spacer(Modifier.height(8.dp))
                            Text("You move the data", style = MaterialTheme.typography.headlineSmall)
                            Text(
                                "There is no automatic cloud sync, remote gateway or hidden device backup. Your vault stays encrypted in app-private storage; every transfer is deliberate.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }

            SectionTitle("Bring in knowledge")
            StarterImportPanel(
                repo = repo,
                onImported = { },
                onOpenBrowser = onOpenBrowser,
            )

            SectionTitle("Encrypted backup & restore")
            GlassCard(accent = Violet, padding = 16.dp) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    IconTile(icon = SvIcons.shield, tint = TilePurple, size = 44.dp, iconSize = 22.dp, corner = 14.dp)
                    Column(Modifier.weight(1f)) {
                        Text("Portable, passphrase-protected backups", style = MaterialTheme.typography.titleMedium)
                        Text(
                            "Export an Argon2id + XChaCha20-Poly1305 backup file and save or share it yourself. Import merges with conflict handling into this vault.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(Modifier.height(12.dp))
                PrimaryButton("Open backup & restore", Modifier.fillMaxWidth(), onClick = onOpenBackup)
            }

            SectionTitle("What stays separate")
            GlassCard(padding = 12.dp) {
                SettingsRow(
                    icon = SvIcons.terminal,
                    iconTint = Cyan,
                    title = "Local MCP is not sync",
                    subtitle = "AI clients on this phone or private Wi-Fi read the live vault. Nothing is uploaded to a SecretVault server.",
                )
                SettingsRow(
                    icon = SvIcons.cloud_off,
                    iconTint = Amber,
                    title = "No background upload",
                    subtitle = "Only Android's local app-private storage holds your vault until you export a backup.",
                )
            }
            Spacer(Modifier.height(18.dp))
            BrandPromiseStrip()
            Spacer(Modifier.height(16.dp))
        }
    }
}
