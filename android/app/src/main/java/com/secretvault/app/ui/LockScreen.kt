package com.secretvault.app.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.secretvault.app.data.VaultRepository
import kotlinx.coroutines.launch

@Composable
fun LockScreen(repo: VaultRepository, onUnlocked: () -> Unit) {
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
    val pulse by animateFloatAsState(targetValue = if (loading) 1.06f else 1f, animationSpec = tween(700), label = "pulse")

    GradientBackground {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 24.dp, vertical = 48.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Spacer(Modifier.height(28.dp))
            Box(
                modifier = Modifier
                    .size(76.dp)
                    .clip(RoundedCornerShape(20.dp))
                    .background(MaterialTheme.colorScheme.surfaceVariant)
                    .border(1.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(20.dp)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Default.Lock, contentDescription = null, tint = VioletBright, modifier = Modifier.size(32.dp))
            }
            Spacer(Modifier.height(18.dp))
            Text("SecretVault", style = MaterialTheme.typography.displaySmall, fontWeight = FontWeight.Bold)
            Text(
                "Your encrypted second brain",
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(30.dp))

            GlassCard(accent = Violet) {
                Text(
                    if (initialized) "Vault locked" else "Create your vault",
                    style = MaterialTheme.typography.titleLarge,
                )
                Spacer(Modifier.height(6.dp))
                Text(
                    if (initialized) {
                        "Unlock with your device-bound Android Keystore key. Your master key never leaves this device."
                    } else {
                        "A random 256-bit master key is generated locally and wrapped by Android Keystore. All memory fields are encrypted with XChaCha20-Poly1305 before being written to SQLite."
                    },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(16.dp))
                ErrorBanner(error) { error = null }
                PrimaryButton(
                    text = if (initialized) "Unlock vault" else "Create encrypted vault",
                    loading = loading,
                    onClick = {
                        runner.run({ loading = it }, { error = it }) {
                            if (initialized) {
                                repo.unlock()
                            } else {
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
                Column(modifier = Modifier.padding(top = 14.dp)) {
                    GlassCard(accent = Amber) {
                        Text("Vault master key (64 hex characters)", style = MaterialTheme.typography.titleMedium, color = Amber)
                        Spacer(Modifier.height(6.dp))
                        Text(
                            "This is the raw 256-bit key that encrypts your local vault. Normally it is wrapped by Android Keystore and never shown. Write it down and keep it offline: anyone with this key and a copy of the vault database or backup files can decrypt them. If the Keystore key is lost with this device, this is the only way to decrypt an exported database copy.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(10.dp))
                        SelectionContainer {
                            Text(
                                recoveryKey ?: "",
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(22.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Pill("AES-GCM Keystore wrap", VioletBright)
                Pill("XChaCha20", Cyan)
            }
            Spacer(Modifier.height(10.dp))
            Text(
                "No account required. No analytics. Cloud sync is opt-in and separate.",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(16.dp))
        }
    }
}
