package com.secretvault.app.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.secretvault.app.data.VaultRepository
import kotlinx.coroutines.launch

/**
 * Screen 1 of 17: Onboarding. First-run explains the local-only model and
 * creates the Keystore-wrapped vault; returning users unlock it here.
 */
@Composable
fun OnboardingScreen(repo: VaultRepository, onUnlocked: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var showRecovery by remember { mutableStateOf(false) }
    var recoveryKey by remember { mutableStateOf<String?>(null) }
    var initialized by remember { mutableStateOf(repo.isInitialized) }
    val settings = LocalAppSettings.current
    val sound = LocalSound.current

    GradientBackground {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp, vertical = 36.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                modifier = Modifier
                    .size(68.dp)
                    .clip(RoundedCornerShape(18.dp))
                    .background(MaterialTheme.colorScheme.primaryContainer)
                    .border(1.dp, MaterialTheme.colorScheme.primary.copy(alpha = 0.5f), RoundedCornerShape(18.dp)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Default.Lock, contentDescription = null, tint = VioletBright, modifier = Modifier.size(30.dp))
            }
            Spacer(Modifier.height(14.dp))
            Text("SecretVault", style = MaterialTheme.typography.displaySmall, fontWeight = FontWeight.Bold)
            Text(
                "Your private second brain, running on this phone",
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(22.dp))

            GlassCard(accent = Violet) {
                Text(
                    if (initialized) "Welcome back" else "A local-first second brain",
                    style = MaterialTheme.typography.headlineSmall,
                )
                Spacer(Modifier.height(8.dp))
                if (!initialized) {
                    Text(
                        "Capture notes, projects and documents in an encrypted vault you control. No account, no subscription, no cloud requirement.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Spacer(Modifier.height(12.dp))
                    OnboardingPoint("1", "Encrypted on this phone", "XChaCha20-Poly1305 field encryption with a key wrapped by Android Keystore.")
                    OnboardingPoint("2", "AI connects locally", "Your phone hosts the MCP server in a foreground service. No public internet listener.")
                    OnboardingPoint("3", "Start organized", "Import the bundled fictional Starter Vault or bring your own Markdown ZIP.")
                } else {
                    Text(
                        "Unlock with your device-bound Android Keystore key. Your master key stays wrapped on this phone and is not sent anywhere.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Spacer(Modifier.height(16.dp))
                ErrorBanner(error) { error = null }
                PrimaryButton(
                    text = if (initialized) "Unlock vault" else "Create encrypted vault",
                    loading = loading,
                    modifier = Modifier.fillMaxWidth(),
                    onClick = {
                        runner.run({ loading = it }, { error = it }) {
                            if (initialized) repo.unlock() else {
                                repo.createVault()
                                initialized = true
                            }
                            if (settings.hapticsEnabled) haptic(context, 2)
                            if (settings.soundsEnabled) sound?.play("unlock")
                            onUnlocked()
                        }
                    },
                )
                if (initialized) {
                    Spacer(Modifier.height(8.dp))
                    SecondaryButton(
                        text = if (showRecovery) "Hide master key" else "Show master key (recovery)",
                        modifier = Modifier.fillMaxWidth(),
                        onClick = {
                            if (!showRecovery) {
                                runner.run({ loading = it }, { error = it }) {
                                    recoveryKey = repo.recoveryKeyHex()
                                    if (recoveryKey == null) error = "Master key unavailable on this device"
                                }
                            }
                            showRecovery = !showRecovery
                        },
                    )
                }
            }

            AnimatedVisibility(visible = showRecovery && recoveryKey != null) {
                Column(modifier = Modifier.padding(top = 12.dp)) {
                    GlassCard(accent = Amber) {
                        Text("Vault master key (64 hex characters)", style = MaterialTheme.typography.titleMedium, color = Amber)
                        Spacer(Modifier.height(6.dp))
                        Text(
                            "This raw key decrypts your local vault and exported database copies. Keep it offline. Anyone with this key and a copy of your data can read it. If the Keystore key is lost with this phone, this is the only way to recover an exported database copy.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(10.dp))
                        SelectionContainer {
                            Text(recoveryKey ?: "", style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
                        }
                    }
                }
            }

            Spacer(Modifier.height(18.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Pill("No account", Mint)
                Pill("Offline-first", Cyan)
                Pill("Phone-hosted MCP", VioletBright)
            }
            Spacer(Modifier.height(10.dp))
            Text(
                "Free and local by design. Optional support: discord.gg/csnXKkxdt",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(20.dp))
        }
    }
}

@Composable
private fun OnboardingPoint(number: String, title: String, detail: String) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(
            modifier = Modifier
                .size(26.dp)
                .clip(RoundedCornerShape(8.dp))
                .background(Violet.copy(alpha = 0.16f)),
            contentAlignment = Alignment.Center,
        ) {
            Text(number, style = MaterialTheme.typography.labelLarge, color = VioletBright)
        }
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
