package com.secretvault.app.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.secretvault.app.data.VaultRepository
import kotlinx.coroutines.launch

/**
 * Screen 1 of 17: Onboarding. First run creates the Keystore-wrapped vault;
 * returning users unlock it here. The visual language is cosmic and calm:
 * gem wordmark, original aurora mountain hero, one primary action, honest local-only
 * promises.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun OnboardingScreen(repo: VaultRepository, onUnlocked: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val runner = remember { ActionRunner(scope) }
    val uriHandler = LocalUriHandler.current
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var showRecovery by remember { mutableStateOf(false) }
    var recoveryKey by remember { mutableStateOf<String?>(null) }
    var initialized by remember { mutableStateOf(repo.isInitialized) }
    var copied by remember { mutableStateOf(false) }
    var recoveryRevealed by remember { mutableStateOf(false) }
    val settings = LocalAppSettings.current
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) {
                recoveryRevealed = false
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            if (copied) clearSensitiveClipboard(context)
        }
    }

    GradientBackground {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(top = 18.dp, bottom = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            GemLogo(modifier = Modifier.size(88.dp))
            Spacer(Modifier.height(4.dp))
            SecretVaultWordmark(fontSize = 38.sp)
            Spacer(Modifier.height(4.dp))
            Text(
                "Your private second brain",
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(22.dp))

            Box(modifier = Modifier.fillMaxWidth()) {
                AuroraMountains(modifier = Modifier.fillMaxWidth().height(196.dp))
                Column(
                    modifier = Modifier
                        .align(Alignment.BottomStart)
                        .padding(16.dp),
                ) {
                    Pill("Encrypted on this phone", Mint)
                }
            }

            Spacer(Modifier.height(18.dp))

            GlassCard(accent = Violet, padding = 18.dp) {
                Text(
                    if (initialized) "Welcome back" else "A vault only you can open",
                    style = MaterialTheme.typography.headlineSmall,
                )
                Spacer(Modifier.height(6.dp))
                Text(
                    if (initialized) {
                        "Unlock locally with your Android Keystore key. Nothing leaves this phone."
                    } else {
                        "Encrypted notes, projects and documents on this phone. No account or cloud."
                    },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )

                if (!initialized) {
                    Spacer(Modifier.height(14.dp))
                    OnboardingFeature(
                        icon = SvIcons.encrypted,
                        tint = Violet,
                        title = "Field-encrypted vault",
                        detail = "XChaCha20-Poly1305 + Keystore-wrapped key",
                    )
                    OnboardingFeature(
                        icon = SvIcons.terminal,
                        tint = Cyan,
                        title = "AI connects locally",
                        detail = "Scoped MCP server hosted by your phone",
                    )
                    OnboardingFeature(
                        icon = SvIcons.folder_managed,
                        tint = Amber,
                        title = "Start organized",
                        detail = "Create projects and capture notes, links or files",
                    )
                } else {
                    Spacer(Modifier.height(12.dp))
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Pill("Vault on device", Cyan)
                        Pill("No account", Mint)
                    }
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
                            onUnlocked()
                        }
                    },
                )
                if (initialized) {
                    Spacer(Modifier.height(8.dp))
                    SecondaryButton(
                        text = if (showRecovery) "Hide recovery key" else "Show recovery key",
                        modifier = Modifier.fillMaxWidth(),
                        onClick = {
                            if (!showRecovery) {
                                runner.run({ loading = it }, { error = it }) {
                                    recoveryKey = repo.recoveryKeyHex()
                                    if (recoveryKey == null) error = "Master key unavailable on this device"
                                }
                            }
                            showRecovery = !showRecovery
                            copied = false
                            recoveryRevealed = false
                        },
                    )
                }
            }

            AnimatedVisibility(visible = showRecovery && recoveryKey != null) {
                Column(modifier = Modifier.fillMaxWidth().padding(top = 12.dp)) {
                    GlassCard(accent = Amber) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                "Vault master key",
                                style = MaterialTheme.typography.titleMedium,
                                color = Amber,
                                modifier = Modifier.weight(1f),
                            )
                            Pill("64 hex", Amber)
                        }
                        Spacer(Modifier.height(6.dp))
                        Text(
                            "This raw key decrypts copies of your vault. Keep it offline; it is the only recovery if this phone is lost.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Spacer(Modifier.height(10.dp))
                        SelectionContainer {
                            Text(
                                if (recoveryRevealed) recoveryKey ?: "" else "••••••••••••••••••••••••••••••••••••••••••••••••••••••••••••••••",
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                        Spacer(Modifier.height(10.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            SecondaryButton(
                                text = if (recoveryRevealed) "Hide key" else "Reveal key",
                                modifier = Modifier.weight(1f),
                            ) { recoveryRevealed = !recoveryRevealed }
                            SecondaryButton(
                                text = if (copied) "Copied" else "Copy recovery key",
                                modifier = Modifier.weight(1f),
                                onClick = {
                                    recoveryKey?.let {
                                        copySensitiveClipboard(context, "SecretVault recovery key", it)
                                        copied = true
                                    }
                                },
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(18.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Pill("Offline-first", Cyan)
                Pill("Phone-hosted MCP", VioletBright)
                Pill("Free", Mint)
            }
            Spacer(Modifier.height(16.dp))
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(50))
                    .then(
                        Modifier.clickableNoRipple {
                            runCatching { uriHandler.openUri("https://discord.gg/csnXKkxdt") }
                        }
                    )
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                SvIcon(SvIcons.forum, null, Modifier.size(16.dp), tint = VioletBright)
                Text(
                    "Join the community · discord.gg/csnXKkxdt",
                    style = MaterialTheme.typography.labelMedium,
                    color = VioletBright,
                )
            }
            BrandPromiseStrip()
        }
    }
}

@Composable
private fun OnboardingFeature(icon: Int, tint: androidx.compose.ui.graphics.Color, title: String, detail: String) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        IconTile(icon = icon, tint = tint, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            Text(
                detail,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** Tiny helper to keep clickable without ripple import clutter in call sites. */
@Composable
private fun Modifier.clickableNoRipple(onClick: () -> Unit): Modifier {
    val interaction = remember { MutableInteractionSource() }
    return this.svPressScale(interactionSource = interaction).clickable(
        interactionSource = interaction,
        indication = null,
        onClick = onClick,
    )
}
