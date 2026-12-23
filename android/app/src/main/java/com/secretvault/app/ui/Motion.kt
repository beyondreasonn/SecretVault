package com.secretvault.app.ui

import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer

/**
 * Lightweight interaction motion inspired by motiondivision/motion (MIT)
 * principles, implemented directly for Jetpack Compose: spring press feedback
 * on the render thread, no decorative loops, and reduced-motion support.
 *
 * We keep spring physics for direct manipulation/press feedback and avoid
 * looping decorative animations. Motion is disabled when the user enables
 * "Reduce motion" or Android's animator duration scale is 0.
 */
val LocalReducedMotion = staticCompositionLocalOf { false }

object SvMotion {
    const val FAST_MS = 140
    const val STANDARD_MS = 220
    const val PRESS_SCALE = 0.975f
    const val EXIT_SCALE = 0.99f
}

/** Adds lightweight spring press feedback on the render thread (graphicsLayer only). */
@Composable
fun Modifier.svPressScale(
    enabled: Boolean = true,
    interactionSource: MutableInteractionSource? = null,
): Modifier {
    val reduced = LocalReducedMotion.current
    val source = interactionSource ?: remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val scale by animateFloatAsState(
        targetValue = if (enabled && !reduced && pressed) SvMotion.PRESS_SCALE else 1f,
        animationSpec = spring(
            dampingRatio = Spring.DampingRatioMediumBouncy,
            stiffness = Spring.StiffnessMediumLow,
        ),
        label = "svPressScale",
    )
    return this.graphicsLayer {
        scaleX = scale
        scaleY = scale
    }
}
