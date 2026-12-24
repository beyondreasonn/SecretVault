package com.secretvault.app.ui

import android.content.Context
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.secretvault.app.data.OperationProgress
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

fun haptic(context: Context, kind: Int = 1) {
    try {
        val vibrator = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val manager = context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as VibratorManager
            manager.defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            context.getSystemService(Context.VIBRATOR_SERVICE) as Vibrator
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            vibrator.vibrate(VibrationEffect.createOneShot(if (kind == 2) 28 else 12, VibrationEffect.DEFAULT_AMPLITUDE))
        } else {
            @Suppress("DEPRECATION")
            vibrator.vibrate(if (kind == 2) 28 else 12)
        }
    } catch (_: Exception) {
    }
}

private fun Modifier.cosmicBackdrop(dark: Boolean, base: Color, topGlow: Color, bottomGlow: Color): Modifier =
    drawBehind {
        drawRect(base)
        val w = size.width
        val h = size.height
        if (dark) {
            drawRect(
                brush = Brush.radialGradient(
                    colors = listOf(topGlow.copy(alpha = 0.42f), topGlow.copy(alpha = 0.14f), Color.Transparent),
                    center = Offset(w * 0.12f, h * 0.04f),
                    radius = w * 1.05f,
                ),
            )
            drawRect(
                brush = Brush.radialGradient(
                    colors = listOf(bottomGlow.copy(alpha = 0.34f), bottomGlow.copy(alpha = 0.10f), Color.Transparent),
                    center = Offset(w * 0.95f, h * 0.80f),
                    radius = w * 0.95f,
                ),
            )
            drawRect(
                brush = Brush.radialGradient(
                    colors = listOf(Color(0xFF4B2AA8).copy(alpha = 0.16f), Color.Transparent),
                    center = Offset(w * 0.50f, h * 0.48f),
                    radius = w * 0.75f,
                ),
            )
            // Restrained static star dust. No animation loop.
            val stars = listOf(
                0.08f to 0.07f, 0.22f to 0.13f, 0.35f to 0.05f, 0.58f to 0.09f,
                0.76f to 0.06f, 0.91f to 0.15f, 0.14f to 0.24f, 0.47f to 0.20f,
                0.65f to 0.27f, 0.86f to 0.32f, 0.06f to 0.44f, 0.93f to 0.50f,
                0.18f to 0.62f, 0.80f to 0.68f, 0.10f to 0.82f, 0.90f to 0.90f,
            )
            stars.forEachIndexed { index, (x, y) ->
                drawCircle(
                    color = Color.White.copy(alpha = if (index % 3 == 0) 0.24f else 0.12f),
                    radius = if (index % 4 == 0) 1.5.dp.toPx() else 1.dp.toPx(),
                    center = Offset(w * x, h * y),
                )
            }
            drawRect(
                brush = Brush.verticalGradient(
                    listOf(Color.Transparent, Color(0xFF04030A).copy(alpha = 0.55f)),
                    startY = h * 0.62f,
                    endY = h,
                ),
            )
        } else {
            drawRect(
                brush = Brush.radialGradient(
                    colors = listOf(topGlow.copy(alpha = 0.20f), Color.Transparent),
                    center = Offset(w * 0.1f, h * 0.05f),
                    radius = w,
                ),
            )
            drawRect(
                brush = Brush.radialGradient(
                    colors = listOf(bottomGlow.copy(alpha = 0.16f), Color.Transparent),
                    center = Offset(w * 0.95f, h * 0.85f),
                    radius = w * 0.9f,
                ),
            )
        }
    }

@Composable
fun GradientBackground(content: @Composable () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val dark = colors.background.luminance() < 0.5f
    Box(
        modifier = Modifier
            .fillMaxSize()
            .cosmicBackdrop(
                dark = dark,
                base = colors.background,
                topGlow = if (dark) Color(0xFF6D3DF5) else Violet,
                bottomGlow = if (dark) Color(0xFF4A238F) else VioletPink,
            ),
    ) { content() }
}

@Composable
fun GlassCard(
    modifier: Modifier = Modifier,
    onClick: (() -> Unit)? = null,
    accent: Color? = null,
    padding: Dp = 16.dp,
    content: @Composable () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val dark = colors.background.luminance() < 0.5f
    val shape = RoundedCornerShape(SvRadius.card)
    val start = when {
        accent != null -> accent.copy(alpha = if (dark) 0.20f else 0.11f).compositeOver(colors.surfaceVariant)
        dark -> Color(0xFF1C1336)
        else -> colors.surfaceVariant
    }
    val end = if (dark) Color(0xFF100B1F) else colors.surfaceContainerLow
    val borderColor = when {
        accent != null -> accent.copy(alpha = 0.42f)
        dark -> Violet.copy(alpha = 0.22f)
        else -> colors.outlineVariant
    }
    val base = modifier
        .fillMaxWidth()
        .clip(shape)
        .background(Brush.linearGradient(listOf(start, end)))
        .border(1.dp, borderColor, shape)
    if (onClick != null) {
        val interaction = remember { MutableInteractionSource() }
        Box(
            modifier = base
                .svPressScale(interactionSource = interaction)
                .clickable(
                    interactionSource = interaction,
                    indication = LocalIndication.current,
                    onClick = onClick,
                )
        ) {
            Column(modifier = Modifier.padding(padding)) { content() }
        }
    } else {
        Box(modifier = base) {
            Column(modifier = Modifier.padding(padding)) { content() }
        }
    }
}

@Composable
fun GradientPillSurface(
    modifier: Modifier = Modifier,
    brush: Brush = SvGradients.primaryBrush,
    shape: RoundedCornerShape = RoundedCornerShape(50),
    content: @Composable () -> Unit,
) {
    Box(
        modifier = modifier
            .clip(shape)
            .background(brush),
        contentAlignment = Alignment.Center,
    ) { content() }
}

@Composable
fun SvGlassIconButton(
    icon: Int,
    contentDescription: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tint: Color = MaterialTheme.colorScheme.onSurface,
) {
    val colors = MaterialTheme.colorScheme
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier = modifier
            .size(44.dp)
            .clip(CircleShape)
            .background(colors.surfaceVariant.copy(alpha = 0.9f))
            .border(1.dp, colors.outline.copy(alpha = 0.55f), CircleShape)
            .svPressScale(interactionSource = interaction)
            .clickable(interactionSource = interaction, indication = LocalIndication.current, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        SvIcon(icon, contentDescription, Modifier.size(22.dp), tint = tint)
    }
}

@Composable
fun ScreenTitle(title: String, subtitle: String? = null, trailing: @Composable (() -> Unit)? = null) {
    Row(modifier = Modifier.fillMaxWidth().padding(bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(modifier = Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.headlineMedium)
            if (subtitle != null) {
                Text(subtitle, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        if (trailing != null) trailing()
    }
}

@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        modifier = modifier.padding(top = 18.dp, bottom = 8.dp),
        style = MaterialTheme.typography.titleMedium,
        color = MaterialTheme.colorScheme.onSurface,
    )
}

@Composable
fun SectionHeader(
    title: String,
    modifier: Modifier = Modifier,
    actionLabel: String? = null,
    onAction: (() -> Unit)? = null,
) {
    Row(
        modifier = modifier.fillMaxWidth().padding(top = 18.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
        if (actionLabel != null) {
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(50))
                    .clickable(enabled = onAction != null) { onAction?.invoke() }
                    .padding(horizontal = 6.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(actionLabel, style = MaterialTheme.typography.labelLarge, color = VioletBright)
                SvIcon(SvIcons.chevron_right, null, Modifier.size(16.dp), tint = VioletBright)
            }
        }
    }
}

@Composable
fun PrimaryButton(
    text: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    loading: Boolean = false,
    onClick: () -> Unit,
) {
    val shape = RoundedCornerShape(50)
    val interaction = remember { MutableInteractionSource() }
    val clickable = enabled && !loading
    val brush = if (clickable) SvGradients.primaryBrush else SolidColor(MaterialTheme.colorScheme.outline.copy(alpha = 0.7f))
    Box(
        modifier = modifier
            .heightIn(min = 52.dp)
            .then(if (clickable) Modifier.shadow(10.dp, shape, ambientColor = Violet, spotColor = Violet) else Modifier)
            .clip(shape)
            .background(brush)
            .border(1.dp, if (clickable) Color.White.copy(alpha = 0.18f) else Color.Transparent, shape)
            .svPressScale(enabled = clickable, interactionSource = interaction)
            .clickable(
                interactionSource = interaction,
                indication = LocalIndication.current,
                enabled = clickable,
                onClick = onClick,
            )
            .padding(horizontal = 20.dp, vertical = 13.dp),
        contentAlignment = Alignment.Center,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.Center) {
            if (loading) {
                CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp, color = Color.White)
                Spacer(Modifier.width(8.dp))
            }
            Text(
                text,
                style = MaterialTheme.typography.labelLarge,
                color = if (clickable) Color.White else MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
        }
    }
}

@Composable
fun SecondaryButton(
    text: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(50)
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier = modifier
            .heightIn(min = 50.dp)
            .clip(shape)
            .background(colors.surfaceVariant.copy(alpha = if (enabled) 0.85f else 0.4f))
            .border(1.dp, if (enabled) Violet.copy(alpha = 0.48f) else colors.outlineVariant, shape)
            .svPressScale(enabled = enabled, interactionSource = interaction)
            .clickable(
                interactionSource = interaction,
                indication = LocalIndication.current,
                enabled = enabled,
                onClick = onClick,
            )
            .padding(horizontal = 18.dp, vertical = 12.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text,
            style = MaterialTheme.typography.labelLarge,
            color = if (enabled) colors.onSurface else colors.onSurfaceVariant.copy(alpha = 0.6f),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
}

/** Explicit pagination control so large lists stay reachable without loading everything at once. */
@Composable
fun LoadMoreButton(
    label: String,
    loadedCount: Int,
    loading: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    SecondaryButton(
        text = if (loading) "Loading…" else "$label · $loadedCount loaded",
        modifier = modifier.fillMaxWidth(),
        enabled = !loading,
        onClick = onClick,
    )
}

@Composable
fun Pill(text: String, color: Color = Violet, modifier: Modifier = Modifier) {
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(50))
            .background(color.copy(alpha = 0.15f))
            .border(1.dp, color.copy(alpha = 0.32f), RoundedCornerShape(50))
            .padding(horizontal = 10.dp, vertical = 5.dp),
    ) {
        Text(
            text,
            style = MaterialTheme.typography.labelSmall,
            color = color,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Pill-shaped selectable filter chip with a comfortable touch target. */
@Composable
fun SvFilterChip(text: String, selected: Boolean, color: Color = Violet, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(50)
    val interaction = remember { MutableInteractionSource() }
    val selectedBrush = Brush.horizontalGradient(
        listOf(color, color.copy(alpha = 0.78f).compositeOver(colors.surface))
    )
    Box(
        modifier = modifier
            .heightIn(min = 44.dp)
            .clip(shape)
            .background(if (selected) selectedBrush else SolidColor(colors.surfaceVariant.copy(alpha = 0.82f)))
            .border(1.dp, if (selected) Color.White.copy(alpha = 0.20f) else colors.outline.copy(alpha = 0.55f), shape)
            .svPressScale(interactionSource = interaction)
            .clickable(interactionSource = interaction, indication = LocalIndication.current, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 9.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text,
            style = MaterialTheme.typography.labelLarge,
            color = if (selected) Color.White else colors.onSurfaceVariant,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
}

private fun onTintColor(tint: Color): Color =
    if (tint.luminance() > 0.58f) Color(0xFF1A1033) else Color.White

@Composable
fun IconTile(
    icon: Int,
    tint: Color,
    modifier: Modifier = Modifier,
    size: Dp = 46.dp,
    iconSize: Dp = 24.dp,
    corner: Dp = 15.dp,
) {
    val shape = RoundedCornerShape(corner)
    Box(
        modifier = modifier
            .size(size)
            .clip(shape)
            .background(Brush.linearGradient(listOf(tint, tint.copy(alpha = 0.72f).compositeOver(Color(0xFF120B26)))))
            .border(1.dp, Color.White.copy(alpha = 0.18f), shape),
        contentAlignment = Alignment.Center,
    ) {
        SvIcon(icon, null, Modifier.size(iconSize), tint = onTintColor(tint))
    }
}

@Composable
fun MetaRow(label: String, value: String) {
    // Proportional columns instead of a fixed 116dp label width so long labels
    // wrap cleanly on narrow phones and with large accessibility font scales.
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 5.dp),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            label,
            modifier = Modifier.weight(0.42f),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Text(
            value,
            modifier = Modifier.weight(0.58f),
            style = MaterialTheme.typography.bodyMedium,
            textAlign = TextAlign.End,
            color = MaterialTheme.colorScheme.onSurface,
        )
    }
}

@Composable
fun StatTile(
    label: String,
    value: String,
    accent: Color,
    modifier: Modifier = Modifier,
    icon: Int? = null,
) {
    GlassCard(modifier = modifier, padding = 12.dp, accent = null) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (icon != null) {
                IconTile(icon = icon, tint = accent, size = 34.dp, iconSize = 18.dp, corner = 11.dp)
            }
            Column(Modifier.weight(1f)) {
                Text(
                    value,
                    style = MaterialTheme.typography.headlineSmall,
                    color = accent,
                    maxLines = 2,
                )
                Text(
                    label,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                )
            }
        }
    }
}

@Composable
fun ErrorBanner(message: String?, onDismiss: (() -> Unit)? = null) {
    AnimatedVisibility(visible = !message.isNullOrBlank()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 8.dp)
                .clip(RoundedCornerShape(18.dp))
                .background(Rose.copy(alpha = 0.13f))
                .border(1.dp, Rose.copy(alpha = 0.38f), RoundedCornerShape(18.dp))
                .padding(start = 14.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SvIcon(SvIcons.error, null, Modifier.size(18.dp), tint = Rose)
            Spacer(Modifier.width(8.dp))
            Text(message ?: "", modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, color = Rose)
            if (onDismiss != null) {
                Box(
                    modifier = Modifier
                        .size(44.dp)
                        .clip(CircleShape)
                        .clickable(onClick = onDismiss),
                    contentAlignment = Alignment.Center,
                ) {
                    SvIcon(SvIcons.close, "Dismiss", Modifier.size(18.dp), tint = Rose)
                }
            }
        }
    }
}

@Composable
fun EmptyState(
    title: String,
    detail: String,
    icon: Int = SvIcons.notes,
    action: (@Composable () -> Unit)? = null,
) {
    Column(
        modifier = Modifier.fillMaxWidth().padding(vertical = 30.dp, horizontal = 16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            modifier = Modifier
                .size(68.dp)
                .clip(CircleShape)
                .background(Brush.radialGradient(listOf(Violet.copy(alpha = 0.36f), Color(0xFF1B1336)))),
            contentAlignment = Alignment.Center,
        ) {
            SvIcon(icon, null, Modifier.size(30.dp), tint = VioletBright)
        }
        Spacer(Modifier.height(14.dp))
        Text(title, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
        Spacer(Modifier.height(5.dp))
        Text(
            detail,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        if (action != null) {
            Spacer(Modifier.height(14.dp))
            action()
        }
    }
}

@Composable
fun SkeletonList(rows: Int = 4) {
    if (LocalReducedMotion.current) {
        // Static placeholder when the user asked for reduced motion or the
        // system animator scale is off; no infinite transition is created.
        SkeletonRows(rows, alpha = 0.46f)
    } else {
        val transition = rememberInfiniteTransition(label = "skeleton")
        val alpha by transition.animateFloat(
            initialValue = 0.32f,
            targetValue = 0.62f,
            animationSpec = infiniteRepeatable(
                animation = tween(900),
                repeatMode = RepeatMode.Reverse,
            ),
            label = "skeletonAlpha",
        )
        SkeletonRows(rows, alpha)
    }
}

@Composable
private fun SkeletonRows(rows: Int, alpha: Float) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        repeat(rows) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(74.dp)
                    .alpha(alpha)
                    .clip(RoundedCornerShape(SvRadius.card))
                    .background(MaterialTheme.colorScheme.surfaceVariant),
            )
        }
    }
}

@Composable
fun LoadingRow(text: String = "Working…") {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(vertical = 12.dp)) {
        CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp, color = Violet)
        Spacer(Modifier.width(10.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
fun ConfirmDialog(
    title: String,
    message: String,
    confirmLabel: String = "Confirm",
    destructive: Boolean = false,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        shape = RoundedCornerShape(SvRadius.sheet),
        title = { Text(title, style = MaterialTheme.typography.titleLarge) },
        text = { Text(message, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) },
        confirmButton = {
            TextButton(onClick = onConfirm) {
                Text(
                    confirmLabel,
                    color = if (destructive) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = MaterialTheme.colorScheme.onSurfaceVariant) } },
        containerColor = MaterialTheme.colorScheme.surfaceVariant,
        titleContentColor = MaterialTheme.colorScheme.onSurface,
        textContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/**
 * Destructive-action confirmation that explains consequences and optionally
 * requires an explicit acknowledgement before the destructive action unlocks.
 */
@Composable
fun DestructiveConfirmDialog(
    title: String,
    message: String,
    confirmLabel: String = "Delete",
    ackLabel: String? = null,
    busy: Boolean = false,
    progress: OperationProgress? = null,
    onCancelProgress: (() -> Unit)? = null,
    cancelling: Boolean = false,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    var acknowledged by remember { mutableStateOf(ackLabel == null) }
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        shape = RoundedCornerShape(SvRadius.sheet),
        title = { Text(title, style = MaterialTheme.typography.titleLarge) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    message,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (ackLabel != null) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(14.dp))
                            .background(MaterialTheme.colorScheme.error.copy(alpha = 0.08f))
                            .clickable(enabled = !busy) { acknowledged = !acknowledged }
                            .padding(horizontal = 8.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Checkbox(
                            checked = acknowledged,
                            onCheckedChange = { acknowledged = it },
                            enabled = !busy,
                        )
                        Text(ackLabel, style = MaterialTheme.typography.bodySmall)
                    }
                }
                if (progress != null) {
                    OperationProgressCard(
                        progress = progress,
                        onCancel = onCancelProgress,
                        cancelling = cancelling,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(enabled = acknowledged && !busy, onClick = onConfirm) {
                Text(
                    confirmLabel,
                    color = if (acknowledged && !busy) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f),
                    fontWeight = FontWeight.SemiBold,
                )
            }
        },
        dismissButton = {
            TextButton(enabled = !busy, onClick = onDismiss) {
                Text("Cancel", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        containerColor = MaterialTheme.colorScheme.surfaceVariant,
        titleContentColor = MaterialTheme.colorScheme.onSurface,
        textContentColor = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
fun SvTextField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    singleLine: Boolean = true,
    minLines: Int = 1,
    maxLines: Int = if (singleLine) 1 else 8,
    enabled: Boolean = true,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    leadingIcon: Int? = null,
    trailingIcon: (@Composable () -> Unit)? = null,
    placeholder: String? = null,
) {
    val colors = MaterialTheme.colorScheme
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        label = { Text(label) },
        placeholder = placeholder?.let { { Text(it, color = colors.onSurfaceVariant.copy(alpha = 0.65f)) } },
        leadingIcon = leadingIcon?.let { { SvIcon(it, null, Modifier.size(21.dp), tint = colors.onSurfaceVariant) } },
        trailingIcon = trailingIcon,
        modifier = modifier.fillMaxWidth(),
        singleLine = singleLine,
        minLines = minLines,
        maxLines = maxLines,
        enabled = enabled,
        visualTransformation = visualTransformation,
        shape = RoundedCornerShape(SvRadius.control),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = Violet,
            unfocusedBorderColor = colors.outline.copy(alpha = 0.65f),
            disabledBorderColor = colors.outlineVariant,
            focusedContainerColor = colors.surfaceVariant.copy(alpha = 0.82f),
            unfocusedContainerColor = colors.surfaceVariant.copy(alpha = 0.62f),
            disabledContainerColor = colors.surfaceVariant.copy(alpha = 0.35f),
            cursorColor = VioletBright,
            focusedLabelColor = VioletBright,
            unfocusedLabelColor = colors.onSurfaceVariant,
            focusedTextColor = colors.onSurface,
            unfocusedTextColor = colors.onSurface,
        ),
    )
}

@Composable
fun SvSearchField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    onSearch: () -> Unit = {},
    visualTransformation: VisualTransformation = VisualTransformation.None,
) {
    val colors = MaterialTheme.colorScheme
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier.fillMaxWidth(),
        singleLine = true,
        visualTransformation = visualTransformation,
        placeholder = { Text(placeholder, color = colors.onSurfaceVariant.copy(alpha = 0.8f), style = MaterialTheme.typography.bodyMedium) },
        leadingIcon = { SvIcon(SvIcons.search, null, Modifier.size(22.dp), tint = colors.onSurfaceVariant) },
        trailingIcon = {
            if (value.isNotBlank()) {
                Box(
                    modifier = Modifier
                        .size(40.dp)
                        .clip(CircleShape)
                        .clickable { onValueChange("") },
                    contentAlignment = Alignment.Center,
                ) {
                    SvIcon(SvIcons.close, "Clear", Modifier.size(18.dp), tint = colors.onSurfaceVariant)
                }
            }
        },
        shape = RoundedCornerShape(50),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        keyboardActions = KeyboardActions(onSearch = { onSearch() }),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = Violet.copy(alpha = 0.8f),
            unfocusedBorderColor = colors.outline.copy(alpha = 0.65f),
            focusedContainerColor = colors.surfaceVariant.copy(alpha = 0.92f),
            unfocusedContainerColor = colors.surfaceVariant.copy(alpha = 0.82f),
            cursorColor = VioletBright,
            focusedTextColor = colors.onSurface,
            unfocusedTextColor = colors.onSurface,
        ),
    )
}

@Composable
fun SvToggle(checked: Boolean, onCheckedChange: (Boolean) -> Unit, modifier: Modifier = Modifier) {
    val reduced = LocalReducedMotion.current
    val thumbOffset by animateDpAsState(
        targetValue = if (checked) 22.dp else 3.dp,
        animationSpec = if (reduced) tween(0) else spring(dampingRatio = Spring.DampingRatioNoBouncy, stiffness = Spring.StiffnessMedium),
        label = "toggleThumb",
    )
    val shape = RoundedCornerShape(50)
    Box(
        modifier = modifier
            .width(48.dp)
            .height(28.dp)
            .clip(shape)
            .background(if (checked) SvGradients.primaryBrush else SolidColor(MaterialTheme.colorScheme.surfaceVariant))
            .border(1.dp, if (checked) Color.White.copy(alpha = 0.28f) else MaterialTheme.colorScheme.outline, shape)
            .minimumInteractiveComponentSize()
            .clickable { onCheckedChange(!checked) },
        contentAlignment = Alignment.CenterStart,
    ) {
        Box(
            modifier = Modifier
                .offset(x = thumbOffset)
                .size(22.dp)
                .clip(CircleShape)
                .background(Color.White)
                .border(1.dp, Color.Black.copy(alpha = 0.06f), CircleShape),
        )
    }
}

@Composable
fun ToggleRow(
    title: String,
    subtitle: String? = null,
    checked: Boolean,
    modifier: Modifier = Modifier,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(RoundedCornerShape(14.dp))
            .clickable { onCheckedChange(!checked) }
            .padding(vertical = 8.dp, horizontal = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 10.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            if (subtitle != null) {
                Text(subtitle, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        SvToggle(checked = checked, onCheckedChange = onCheckedChange)
    }
}

@Composable
fun SettingsRow(
    icon: Int,
    iconTint: Color,
    title: String,
    subtitle: String? = null,
    modifier: Modifier = Modifier,
    onClick: (() -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(vertical = 8.dp, horizontal = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        IconTile(icon = icon, tint = iconTint, size = 40.dp, iconSize = 20.dp, corner = 13.dp)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            if (subtitle != null) {
                Text(
                    subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (trailing != null) {
            trailing()
        } else if (onClick != null) {
            SvIcon(SvIcons.chevron_right, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
fun CollapsibleCard(
    title: String,
    subtitle: String? = null,
    icon: Int? = null,
    iconTint: Color = Violet,
    accent: Color? = null,
    initiallyExpanded: Boolean = false,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    var expanded by rememberSaveable { mutableStateOf(initiallyExpanded) }
    GlassCard(modifier = modifier, accent = if (expanded) accent ?: Violet else accent, padding = 14.dp) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(14.dp))
                .clickable { expanded = !expanded }
                .padding(vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (icon != null) {
                IconTile(icon = icon, tint = iconTint, size = 38.dp, iconSize = 19.dp, corner = 12.dp)
            }
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                if (subtitle != null) {
                    Text(
                        subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Box(
                modifier = Modifier
                    .size(32.dp)
                    .clip(CircleShape)
                    .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.7f)),
                contentAlignment = Alignment.Center,
            ) {
                SvIcon(
                    if (expanded) SvIcons.expand_less else SvIcons.expand_more,
                    if (expanded) "Collapse" else "Expand",
                    Modifier.size(20.dp),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (expanded) {
            Spacer(Modifier.height(12.dp))
            content()
        }
    }
}

@Composable
fun SegmentedToggle(
    options: List<String>,
    selected: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = modifier
            .clip(RoundedCornerShape(50))
            .background(colors.surfaceVariant.copy(alpha = 0.85f))
            .border(1.dp, colors.outline.copy(alpha = 0.55f), RoundedCornerShape(50))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        options.forEach { option ->
            val isSelected = option == selected
            Box(
                modifier = Modifier
                    .weight(1f)
                    .heightIn(min = 40.dp)
                    .clip(RoundedCornerShape(50))
                    .background(if (isSelected) SvGradients.primaryBrush else SolidColor(Color.Transparent))
                    .clickable { onSelect(option) }
                    .padding(horizontal = 16.dp, vertical = 9.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    option,
                    style = MaterialTheme.typography.labelLarge,
                    color = if (isSelected) Color.White else colors.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

@Composable
fun BrandPromiseStrip(modifier: Modifier = Modifier) {
    Text(
        "Lightning Fast  •  Bank-Grade Security  •  Ultra Low RAM  •  Works Offline  •  Completely Free",
        modifier = modifier.padding(horizontal = 8.dp, vertical = 12.dp),
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = TextAlign.Center,
        lineHeight = 18.sp,
    )
}

/**
 * Runs an async repository call with loading/error state.
 *
 * - A newer action cancels the previous one, so rapidly tapping Refresh or
 *   switching filters can never let an older response overwrite newer state.
 * - Cancellation is rethrown instead of being rendered as an error banner.
 * - The previous action's loading flag is cleared synchronously when it is
 *   superseded (including the common "run an action, then refresh()" pattern
 *   where a screen starts a follow-up load from inside a block).
 */
class ActionRunner(private val scope: CoroutineScope) {
    private var job: Job? = null
    private var generation = 0L
    private var activeLoading: ((Boolean) -> Unit)? = null

    fun run(
        setLoading: (Boolean) -> Unit,
        setError: (String?) -> Unit,
        block: suspend () -> Unit,
    ) {
        val previousLoading = activeLoading
        job?.cancel()
        previousLoading?.invoke(false)
        val token = ++generation
        activeLoading = setLoading
        setLoading(true)
        setError(null)
        job = scope.launch {
            try {
                block()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (token == generation) setError(e.message ?: "Operation failed")
            } finally {
                if (token == generation) {
                    setLoading(false)
                    if (activeLoading === setLoading) activeLoading = null
                }
            }
        }
    }

    fun cancel() {
        generation++
        activeLoading?.invoke(false)
        activeLoading = null
        job?.cancel()
        job = null
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SvScaffold(
    title: String,
    subtitle: String? = null,
    onBack: (() -> Unit)? = null,
    actions: @Composable () -> Unit = {},
    content: @Composable (PaddingValues) -> Unit,
) {
    GradientBackground {
        Scaffold(
            containerColor = Color.Transparent,
            topBar = {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .statusBarsPadding()
                        .padding(start = 16.dp, end = 12.dp, top = 10.dp, bottom = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (onBack != null) {
                        SvGlassIconButton(icon = SvIcons.arrow_back, contentDescription = "Back", onClick = onBack)
                    }
                    Column(Modifier.weight(1f)) {
                        Text(
                            title,
                            style = MaterialTheme.typography.headlineSmall,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (!subtitle.isNullOrBlank()) {
                            Text(
                                subtitle,
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        val privacySettings = LocalAppSettings.current
                        val privacyActions = LocalPrivacyActions.current
                        if (privacySettings.privacyMode && privacyActions != null) {
                            SvGlassIconButton(
                                icon = if (privacyActions.revealed) SvIcons.eye_off else SvIcons.eye,
                                contentDescription = if (privacyActions.revealed) "Hide private content" else "Reveal private content",
                                onClick = { privacyActions.onRevealChange(!privacyActions.revealed) },
                            )
                        }
                        actions()
                    }
                }
            },
            content = content,
        )
    }
}

@Composable
fun SmallActionLabel(text: String, color: Color = VioletBright, onClick: () -> Unit) {
    Box(
        modifier = Modifier
            .clip(RoundedCornerShape(50))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 8.dp),
    ) {
        Text(text, style = MaterialTheme.typography.labelLarge, color = color)
    }
}


/** Minimal measurable progress panel used by long-running Rust operations. */
@Composable
fun OperationProgressCard(
    progress: OperationProgress?,
    title: String? = null,
    onCancel: (() -> Unit)? = null,
    cancelling: Boolean = false,
    modifier: Modifier = Modifier,
) {
    if (progress == null) return
    GlassCard(modifier = modifier, accent = Violet, padding = 14.dp) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp, color = VioletBright)
            Column(Modifier.weight(1f)) {
                Text(
                    title ?: progress.label.ifBlank { "Working…" },
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    buildString {
                        val stageText = progress.message.ifBlank { progress.stage.replace('_', ' ') }
                        if (stageText.isNotBlank()) append(stageText)
                        val pct = progress.fraction
                        if (pct != null) {
                            if (isNotEmpty()) append(" · ")
                            append("${(pct * 100).toInt().coerceIn(0, 100)}%")
                        } else if (progress.bytesDone > 0) {
                            if (isNotEmpty()) append(" · ")
                            append(formatBytes(progress.bytesDone))
                            if (progress.bytesTotal > 0) append(" / ${formatBytes(progress.bytesTotal)}")
                        }
                    },
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (onCancel != null) {
                SecondaryButton(
                    text = if (cancelling) "Cancelling…" else "Cancel",
                    enabled = !cancelling,
                    onClick = onCancel,
                )
            }
        }
        Spacer(Modifier.height(10.dp))
        val fraction = progress.fraction
        if (fraction != null) {
            LinearProgressIndicator(
                progress = { fraction },
                modifier = Modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(50)),
                color = VioletBright,
                trackColor = MaterialTheme.colorScheme.surfaceVariant,
            )
        } else {
            LinearProgressIndicator(
                modifier = Modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(50)),
                color = VioletBright,
                trackColor = MaterialTheme.colorScheme.surfaceVariant,
            )
        }
    }
}
