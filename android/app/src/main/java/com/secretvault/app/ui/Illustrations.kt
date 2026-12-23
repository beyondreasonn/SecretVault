package com.secretvault.app.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Original layered violet gem mark used on onboarding and About. */
@Composable
fun GemLogo(modifier: Modifier = Modifier.size(84.dp)) {
    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val cx = w / 2f
        // Soft halo.
        drawCircle(
            brush = Brush.radialGradient(
                listOf(Color(0xFF9B6BFF).copy(alpha = 0.55f), Color(0xFF6D3DF5).copy(alpha = 0.18f), Color.Transparent),
                center = Offset(cx, h * 0.45f),
                radius = w * 0.62f,
            ),
            radius = w * 0.62f,
            center = Offset(cx, h * 0.45f),
        )
        val outline = Path().apply {
            moveTo(cx, h * 0.08f)
            lineTo(w * 0.82f, h * 0.34f)
            lineTo(w * 0.69f, h * 0.76f)
            lineTo(cx, h * 0.94f)
            lineTo(w * 0.31f, h * 0.76f)
            lineTo(w * 0.18f, h * 0.34f)
            close()
        }
        drawPath(
            outline,
            brush = Brush.linearGradient(
                listOf(Color(0xFFE3CEFF), Color(0xFFB178FF), Color(0xFF6D3DF5), Color(0xFF431EA8)),
                start = Offset(w * 0.25f, h * 0.1f),
                end = Offset(w * 0.78f, h * 0.92f),
            ),
        )
        // Crown facet.
        val crown = Path().apply {
            moveTo(cx, h * 0.08f)
            lineTo(w * 0.82f, h * 0.34f)
            lineTo(w * 0.66f, h * 0.42f)
            lineTo(cx, h * 0.30f)
            lineTo(w * 0.34f, h * 0.42f)
            lineTo(w * 0.18f, h * 0.34f)
            close()
        }
        drawPath(crown, brush = Brush.linearGradient(listOf(Color(0xFFFFF4FF).copy(alpha = 0.88f), Color(0xFFD9B8FF).copy(alpha = 0.5f))))
        // Inner facets for a cut-stone effect.
        drawPath(Path().apply {
            moveTo(w * 0.34f, h * 0.42f); lineTo(cx, h * 0.30f); lineTo(cx, h * 0.94f); lineTo(w * 0.31f, h * 0.76f); close()
        }, color = Color.White.copy(alpha = 0.14f))
        drawPath(Path().apply {
            moveTo(w * 0.66f, h * 0.42f); lineTo(cx, h * 0.30f); lineTo(cx, h * 0.94f); lineTo(w * 0.69f, h * 0.76f); close()
        }, color = Color(0xFF2A0D7A).copy(alpha = 0.24f))
        drawPath(outline, color = Color(0xFFEADBFF).copy(alpha = 0.55f), style = Stroke(width = w * 0.018f))
    }
}

@Composable
fun SecretVaultWordmark(
    modifier: Modifier = Modifier,
    fontSize: TextUnit = 34.sp,
) {
    Row(modifier = modifier, horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.Bottom) {
        Text(
            "Secret",
            style = MaterialTheme.typography.displaySmall.copy(
                fontSize = fontSize,
                fontWeight = FontWeight.ExtraBold,
                color = MaterialTheme.colorScheme.onSurface,
            ),
        )
        Text(
            "Vault",
            style = MaterialTheme.typography.displaySmall.copy(
                brush = SvGradients.primaryBrush,
                fontSize = fontSize,
                fontWeight = FontWeight.ExtraBold,
            ),
        )
    }
}

/** Original purple mountain + aurora illustration. Used on onboarding and document headers. */
@Composable
fun AuroraMountains(
    modifier: Modifier = Modifier
        .fillMaxWidth()
        .height(190.dp),
    showFigure: Boolean = true,
) {
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(SvRadius.pane))
            .background(Color(0xFF100A24)),
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val w = size.width
            val h = size.height
            drawRect(Brush.verticalGradient(listOf(Color(0xFF130B2B), Color(0xFF2A1554), Color(0xFF0B0718)), endY = h))
            // Aurora bands.
            drawOval(
                brush = Brush.radialGradient(listOf(Color(0xFFB574FF).copy(alpha = 0.38f), Color.Transparent)),
                topLeft = Offset(w * 0.08f, h * 0.04f),
                size = Size(w * 0.7f, h * 0.55f),
            )
            drawOval(
                brush = Brush.radialGradient(listOf(Color(0xFF6E6BFF).copy(alpha = 0.30f), Color.Transparent)),
                topLeft = Offset(w * 0.42f, -h * 0.05f),
                size = Size(w * 0.68f, h * 0.5f),
            )
            // Sparse stars.
            val stars = listOf(0.12f to 0.12f, 0.28f to 0.08f, 0.46f to 0.16f, 0.62f to 0.07f, 0.78f to 0.17f, 0.90f to 0.10f, 0.35f to 0.24f, 0.69f to 0.25f, 0.18f to 0.29f, 0.84f to 0.30f)
            stars.forEachIndexed { i, (x, y) ->
                drawCircle(Color.White.copy(alpha = 0.35f + (i % 3) * 0.18f), radius = if (i % 4 == 0) 1.8.dp.toPx() else 1.1.dp.toPx(), center = Offset(w * x, h * y))
            }
            // Distant ridge.
            val far = Path().apply {
                moveTo(0f, h * 0.78f)
                lineTo(w * 0.12f, h * 0.62f)
                lineTo(w * 0.23f, h * 0.70f)
                lineTo(w * 0.37f, h * 0.48f)
                lineTo(w * 0.48f, h * 0.63f)
                lineTo(w * 0.61f, h * 0.43f)
                lineTo(w * 0.73f, h * 0.62f)
                lineTo(w * 0.85f, h * 0.54f)
                lineTo(w, h * 0.70f)
                lineTo(w, h)
                lineTo(0f, h)
                close()
            }
            drawPath(far, brush = Brush.verticalGradient(listOf(Color(0xFF6D3DD8), Color(0xFF2B1557)), startY = h * 0.42f, endY = h))
            // Sun glow behind foreground peak.
            drawCircle(
                brush = Brush.radialGradient(listOf(Color(0xFFFFB86B).copy(alpha = 0.30f), Color(0xFFB574FF).copy(alpha = 0.12f), Color.Transparent)),
                radius = w * 0.32f,
                center = Offset(w * 0.68f, h * 0.62f),
            )
            // Mid ridge.
            val mid = Path().apply {
                moveTo(0f, h * 0.90f)
                lineTo(w * 0.16f, h * 0.72f)
                lineTo(w * 0.30f, h * 0.82f)
                lineTo(w * 0.49f, h * 0.58f)
                lineTo(w * 0.62f, h * 0.78f)
                lineTo(w * 0.74f, h * 0.68f)
                lineTo(w * 0.89f, h * 0.82f)
                lineTo(w, h * 0.74f)
                lineTo(w, h)
                lineTo(0f, h)
                close()
            }
            drawPath(mid, brush = Brush.verticalGradient(listOf(Color(0xFF3B2478), Color(0xFF120B27)), startY = h * 0.55f, endY = h))
            // Foreground ridge.
            val front = Path().apply {
                moveTo(0f, h)
                lineTo(0f, h * 0.87f)
                lineTo(w * 0.20f, h * 0.78f)
                lineTo(w * 0.38f, h * 0.90f)
                lineTo(w * 0.58f, h * 0.80f)
                lineTo(w * 0.76f, h * 0.94f)
                lineTo(w, h * 0.84f)
                lineTo(w, h)
                close()
            }
            drawPath(front, color = Color(0xFF090614))
            if (showFigure) {
                val fx = w * 0.70f
                val fy = h * 0.80f
                drawCircle(Color(0xFF07040E), radius = 2.8.dp.toPx(), center = Offset(fx, fy - 10.dp.toPx()))
                drawRoundRect(Color(0xFF07040E), topLeft = Offset(fx - 2.8.dp.toPx(), fy - 7.dp.toPx()), size = Size(5.6.dp.toPx(), 12.dp.toPx()), cornerRadius = CornerRadius(3.dp.toPx()))
                // Tiny backpack glow and staff.
                drawLine(Color(0xFF07040E), Offset(fx + 4.dp.toPx(), fy - 4.dp.toPx()), Offset(fx + 6.dp.toPx(), fy + 10.dp.toPx()), strokeWidth = 1.6.dp.toPx(), cap = StrokeCap.Round)
            }
        }
    }
}

/** Original rocket-over-mountains hero for Project screens. */
@Composable
fun RocketHero(modifier: Modifier = Modifier.fillMaxWidth().height(190.dp)) {
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(SvRadius.pane))
            .background(Color(0xFF0C1230)),
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val w = size.width
            val h = size.height
            drawRect(Brush.verticalGradient(listOf(Color(0xFF0D1030), Color(0xFF251B59), Color(0xFF0A0718)), endY = h))
            drawCircle(
                brush = Brush.radialGradient(listOf(Color(0xFF8D7BFF).copy(alpha = 0.45f), Color.Transparent)),
                radius = w * 0.45f,
                center = Offset(w * 0.55f, h * 0.35f),
            )
            val stars = listOf(0.10f to 0.18f, 0.22f to 0.38f, 0.34f to 0.12f, 0.46f to 0.25f, 0.60f to 0.10f, 0.73f to 0.24f, 0.86f to 0.14f, 0.92f to 0.38f, 0.16f to 0.52f, 0.80f to 0.50f)
            stars.forEachIndexed { i, (x, y) ->
                drawCircle(Color.White.copy(alpha = 0.35f + (i % 3) * 0.2f), radius = if (i % 3 == 0) 1.7.dp.toPx() else 1.dp.toPx(), center = Offset(w * x, h * y))
            }
            // Ringed planet in the upper-right.
            val planet = Offset(w * 0.83f, h * 0.24f)
            drawCircle(brush = Brush.linearGradient(listOf(Color(0xFFC4A7FF), Color(0xFF6D3DF5))), radius = w * 0.075f, center = planet)
            drawOval(
                color = Color(0xFFD8C6FF).copy(alpha = 0.65f),
                topLeft = Offset(planet.x - w * 0.115f, planet.y - w * 0.032f),
                size = Size(w * 0.23f, w * 0.064f),
                style = Stroke(width = 1.8.dp.toPx()),
            )
            // Mountains.
            val ridge = Path().apply {
                moveTo(0f, h)
                lineTo(0f, h * 0.85f)
                lineTo(w * 0.16f, h * 0.66f)
                lineTo(w * 0.30f, h * 0.80f)
                lineTo(w * 0.48f, h * 0.58f)
                lineTo(w * 0.64f, h * 0.80f)
                lineTo(w * 0.82f, h * 0.64f)
                lineTo(w, h * 0.80f)
                lineTo(w, h)
                close()
            }
            drawPath(ridge, brush = Brush.verticalGradient(listOf(Color(0xFF3D2A77), Color(0xFF120B27)), startY = h * 0.55f, endY = h))
            // Rocket.
            val cx = w * 0.45f
            val cy = h * 0.46f
            rotate(degrees = 38f, pivot = Offset(cx, cy)) {
                // Flame.
                val flame = Path().apply {
                    moveTo(cx - 11.dp.toPx(), cy + 34.dp.toPx())
                    lineTo(cx, cy + 72.dp.toPx())
                    lineTo(cx + 11.dp.toPx(), cy + 34.dp.toPx())
                    close()
                }
                drawPath(flame, brush = Brush.verticalGradient(listOf(Color(0xFFFFEDB0), Color(0xFFFF9D5C), Color.Transparent), startY = cy + 30.dp.toPx(), endY = cy + 74.dp.toPx()))
                // Fins.
                drawPath(Path().apply {
                    moveTo(cx - 16.dp.toPx(), cy + 20.dp.toPx()); lineTo(cx - 34.dp.toPx(), cy + 44.dp.toPx()); lineTo(cx - 14.dp.toPx(), cy + 34.dp.toPx()); close()
                }, color = Color(0xFF5C36CF))
                drawPath(Path().apply {
                    moveTo(cx + 16.dp.toPx(), cy + 20.dp.toPx()); lineTo(cx + 34.dp.toPx(), cy + 44.dp.toPx()); lineTo(cx + 14.dp.toPx(), cy + 34.dp.toPx()); close()
                }, color = Color(0xFF5C36CF))
                // Body.
                val body = Path().apply {
                    moveTo(cx, cy - 56.dp.toPx())
                    cubicTo(cx + 26.dp.toPx(), cy - 30.dp.toPx(), cx + 22.dp.toPx(), cy + 8.dp.toPx(), cx + 12.dp.toPx(), cy + 36.dp.toPx())
                    lineTo(cx - 12.dp.toPx(), cy + 36.dp.toPx())
                    cubicTo(cx - 22.dp.toPx(), cy + 8.dp.toPx(), cx - 26.dp.toPx(), cy - 30.dp.toPx(), cx, cy - 56.dp.toPx())
                    close()
                }
                drawPath(body, brush = Brush.linearGradient(listOf(Color(0xFFF1E6FF), Color(0xFFC6A7FF), Color(0xFF8B5CF6)), start = Offset(cx - 24.dp.toPx(), cy - 56.dp.toPx()), end = Offset(cx + 22.dp.toPx(), cy + 36.dp.toPx())))
                // Nose cone accent.
                drawPath(Path().apply {
                    moveTo(cx, cy - 56.dp.toPx())
                    cubicTo(cx + 17.dp.toPx(), cy - 40.dp.toPx(), cx + 20.dp.toPx(), cy - 24.dp.toPx(), cx + 20.dp.toPx(), cy - 16.dp.toPx())
                    lineTo(cx - 20.dp.toPx(), cy - 16.dp.toPx())
                    cubicTo(cx - 20.dp.toPx(), cy - 24.dp.toPx(), cx - 17.dp.toPx(), cy - 40.dp.toPx(), cx, cy - 56.dp.toPx())
                    close()
                }, color = Color(0xFF6D3DF5))
                // Window.
                drawCircle(Color(0xFF1C1440), radius = 13.dp.toPx(), center = Offset(cx, cy - 12.dp.toPx()))
                drawCircle(Color(0xFF6FD4FF), radius = 9.dp.toPx(), center = Offset(cx, cy - 12.dp.toPx()))
                drawCircle(Color.White.copy(alpha = 0.55f), radius = 3.dp.toPx(), center = Offset(cx - 3.dp.toPx(), cy - 15.dp.toPx()))
                // Highlight stripe.
                drawLine(Color.White.copy(alpha = 0.6f), Offset(cx - 13.dp.toPx(), cy + 6.dp.toPx()), Offset(cx - 8.dp.toPx(), cy + 26.dp.toPx()), strokeWidth = 2.4.dp.toPx(), cap = StrokeCap.Round)
            }
        }
    }
}

/** Original shield + padlock illustration for Security settings. */
@Composable
fun ShieldIllustration(modifier: Modifier = Modifier.size(124.dp)) {
    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val cx = w / 2f
        drawCircle(
            brush = Brush.radialGradient(listOf(Color(0xFF9B6BFF).copy(alpha = 0.42f), Color.Transparent)),
            radius = w * 0.58f,
            center = Offset(cx, h * 0.48f),
        )
        val shield = Path().apply {
            moveTo(cx, h * 0.08f)
            lineTo(w * 0.84f, h * 0.20f)
            lineTo(w * 0.79f, h * 0.56f)
            cubicTo(w * 0.75f, h * 0.76f, w * 0.61f, h * 0.88f, cx, h * 0.95f)
            cubicTo(w * 0.39f, h * 0.88f, w * 0.25f, h * 0.76f, w * 0.21f, h * 0.56f)
            lineTo(w * 0.16f, h * 0.20f)
            close()
        }
        drawPath(shield, brush = Brush.linearGradient(listOf(Color(0xFFAA7BFF), Color(0xFF5C2ED4)), start = Offset(w * 0.2f, h * 0.1f), end = Offset(w * 0.8f, h * 0.9f)))
        drawPath(shield, color = Color(0xFFE4CEFF).copy(alpha = 0.7f), style = Stroke(width = 2.4.dp.toPx()))
        // Inner translucent shield plate.
        drawPath(Path().apply {
            moveTo(cx, h * 0.18f); lineTo(w * 0.75f, h * 0.27f); lineTo(w * 0.71f, h * 0.54f)
            cubicTo(w * 0.68f, h * 0.69f, w * 0.58f, h * 0.79f, cx, h * 0.85f)
            cubicTo(w * 0.42f, h * 0.79f, w * 0.32f, h * 0.69f, w * 0.29f, h * 0.54f)
            lineTo(w * 0.25f, h * 0.27f); close()
        }, color = Color(0xFF1A0E3D).copy(alpha = 0.45f))
        // Padlock shackle.
        val lockTop = h * 0.36f
        drawArc(
            color = Color(0xFFF2E8FF),
            startAngle = 180f,
            sweepAngle = 180f,
            useCenter = false,
            topLeft = Offset(cx - 13.dp.toPx(), lockTop),
            size = Size(26.dp.toPx(), 28.dp.toPx()),
            style = Stroke(width = 5.dp.toPx(), cap = StrokeCap.Round),
        )
        // Padlock body.
        drawRoundRect(
            brush = Brush.verticalGradient(listOf(Color(0xFFF5EDFF), Color(0xFFCDB4FF))),
            topLeft = Offset(cx - 18.dp.toPx(), h * 0.48f),
            size = Size(36.dp.toPx(), 28.dp.toPx()),
            cornerRadius = CornerRadius(7.dp.toPx()),
        )
        drawCircle(Color(0xFF3A1D83), radius = 4.dp.toPx(), center = Offset(cx, h * 0.60f))
        drawRoundRect(Color(0xFF3A1D83), topLeft = Offset(cx - 1.5.dp.toPx(), h * 0.60f), size = Size(3.dp.toPx(), 7.dp.toPx()), cornerRadius = CornerRadius(1.5.dp.toPx()))
    }
}

/** Local-device transfer illustration for the Synchronization screen (no cloud syncing implied). */
@Composable
fun LocalTransferIllustration(modifier: Modifier = Modifier.size(150.dp)) {
    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val cx = w / 2f
        val cy = h / 2f
        drawCircle(
            brush = Brush.radialGradient(listOf(Color(0xFF5AD8F5).copy(alpha = 0.28f), Color(0xFF8B5CF6).copy(alpha = 0.14f), Color.Transparent)),
            radius = w * 0.6f,
            center = Offset(cx, cy),
        )
        // Orbiting transfer ring.
        drawArc(
            brush = Brush.sweepGradient(listOf(Color(0xFF5AD8F5), Color(0xFF8B5CF6), Color(0xFF5AD8F5))),
            startAngle = -70f,
            sweepAngle = 300f,
            useCenter = false,
            topLeft = Offset(cx - w * 0.37f, cy - w * 0.37f),
            size = Size(w * 0.74f, w * 0.74f),
            style = Stroke(width = 3.dp.toPx(), cap = StrokeCap.Round),
        )
        // Phone body.
        drawRoundRect(
            brush = Brush.verticalGradient(listOf(Color(0xFF33236A), Color(0xFF17102F))),
            topLeft = Offset(cx - w * 0.16f, cy - h * 0.26f),
            size = Size(w * 0.32f, h * 0.52f),
            cornerRadius = CornerRadius(14.dp.toPx()),
        )
        drawRoundRect(
            color = Color(0xFFD7C4FF),
            topLeft = Offset(cx - w * 0.16f, cy - h * 0.26f),
            size = Size(w * 0.32f, h * 0.52f),
            cornerRadius = CornerRadius(14.dp.toPx()),
            style = Stroke(width = 2.dp.toPx()),
        )
        drawRoundRect(Color(0xFF8B5CF6), topLeft = Offset(cx - w * 0.10f, cy - h * 0.19f), size = Size(w * 0.20f, h * 0.06f), cornerRadius = CornerRadius(3.dp.toPx()))
        // Check circle.
        drawCircle(brush = Brush.linearGradient(listOf(Color(0xFF5EE6AC), Color(0xFF2DBE86))), radius = w * 0.11f, center = Offset(cx, cy + h * 0.02f))
        drawLine(Color(0xFF062B1C), Offset(cx - w * 0.048f, cy + h * 0.02f), Offset(cx - w * 0.012f, cy + h * 0.055f), strokeWidth = 3.dp.toPx(), cap = StrokeCap.Round)
        drawLine(Color(0xFF062B1C), Offset(cx - w * 0.012f, cy + h * 0.055f), Offset(cx + w * 0.055f, cy - h * 0.02f), strokeWidth = 3.dp.toPx(), cap = StrokeCap.Round)
        // Small lock badge.
        drawCircle(Color(0xFF241650), radius = w * 0.075f, center = Offset(cx + w * 0.24f, cy - h * 0.20f))
        drawCircle(Color(0xFFF5EDFF), radius = w * 0.034f, center = Offset(cx + w * 0.24f, cy - h * 0.205f))
        drawRoundRect(Color(0xFFF5EDFF), topLeft = Offset(cx + w * 0.205f, cy - h * 0.205f), size = Size(w * 0.07f, w * 0.058f), cornerRadius = CornerRadius(3.dp.toPx()))
    }
}

/** Original crown artwork for the Account promo card. */
@Composable
fun CrownIllustration(modifier: Modifier = Modifier.size(84.dp)) {
    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val cx = w / 2f
        drawCircle(
            brush = Brush.radialGradient(listOf(Color(0xFFC084FC).copy(alpha = 0.5f), Color.Transparent)),
            radius = w * 0.58f,
            center = Offset(cx, h * 0.48f),
        )
        val crown = Path().apply {
            moveTo(w * 0.18f, h * 0.70f)
            lineTo(w * 0.12f, h * 0.32f)
            lineTo(w * 0.34f, h * 0.50f)
            lineTo(cx, h * 0.20f)
            lineTo(w * 0.66f, h * 0.50f)
            lineTo(w * 0.88f, h * 0.32f)
            lineTo(w * 0.82f, h * 0.70f)
            close()
        }
        drawPath(crown, brush = Brush.linearGradient(listOf(Color(0xFFE7D4FF), Color(0xFFB479FF), Color(0xFF7C43E8))))
        drawRoundRect(
            brush = Brush.horizontalGradient(listOf(Color(0xFFD8B8FF), Color(0xFF8B5CF6), Color(0xFFD8B8FF))),
            topLeft = Offset(w * 0.18f, h * 0.72f),
            size = Size(w * 0.64f, h * 0.10f),
            cornerRadius = CornerRadius(5.dp.toPx()),
        )
        listOf(0.12f to 0.32f, 0.5f to 0.20f, 0.88f to 0.32f).forEach { (x, y) ->
            drawCircle(Color(0xFFFFE6A8), radius = 3.4.dp.toPx(), center = Offset(w * x, h * y))
        }
        listOf(0.34f to 0.64f, 0.5f to 0.64f, 0.66f to 0.64f).forEach { (x, y) ->
            drawCircle(Color(0xFF4C24A8), radius = 2.6.dp.toPx(), center = Offset(w * x, h * y))
        }
    }
}

/** Real-proportion donut ring. Segment values are bytes; no fake quota is drawn. */
@Composable
fun StorageRing(
    segments: List<Pair<Float, Color>>,
    centerTitle: String,
    centerSubtitle: String,
    modifier: Modifier = Modifier,
) {
    Box(modifier = modifier, contentAlignment = Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val stroke = 18.dp.toPx()
            val inset = stroke / 2f + 4.dp.toPx()
            val arcSize = Size(size.width - inset * 2f, size.height - inset * 2f)
            val topLeft = Offset(inset, inset)
            // Soft glow track.
            drawArc(
                color = Violet.copy(alpha = 0.16f),
                startAngle = 0f,
                sweepAngle = 360f,
                useCenter = false,
                topLeft = topLeft,
                size = arcSize,
                style = Stroke(width = stroke + 8.dp.toPx(), cap = StrokeCap.Round),
            )
            drawArc(
                color = Color.White.copy(alpha = 0.09f),
                startAngle = 0f,
                sweepAngle = 360f,
                useCenter = false,
                topLeft = topLeft,
                size = arcSize,
                style = Stroke(width = stroke, cap = StrokeCap.Round),
            )
            val total = segments.sumOf { it.first.toDouble() }.toFloat()
            if (total > 0f) {
                var start = -90f
                val gap = if (segments.count { it.first > 0f } > 1) 5f else 0f
                segments.filter { it.first > 0f }.forEach { (value, color) ->
                    val sweep = (value / total) * 360f
                    val drawSweep = (sweep - gap).coerceAtLeast(1f)
                    drawArc(
                        brush = Brush.sweepGradient(listOf(color.copy(alpha = 0.75f), color, color.copy(alpha = 0.85f))),
                        startAngle = start + gap / 2f,
                        sweepAngle = drawSweep,
                        useCenter = false,
                        topLeft = topLeft,
                        size = arcSize,
                        style = Stroke(width = stroke, cap = StrokeCap.Round),
                    )
                    start += sweep
                }
            }
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(centerTitle, style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
            Text(centerSubtitle, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
    }
}

/** Small decorative aura used behind hero headers. */
@Composable
fun HeroGlow(modifier: Modifier = Modifier, color: Color = Violet) {
    Canvas(modifier = modifier) {
        drawCircle(
            brush = Brush.radialGradient(listOf(color.copy(alpha = 0.36f), color.copy(alpha = 0.10f), Color.Transparent)),
            radius = size.minDimension * 0.55f,
        )
    }
}

/** Reusable labelled ring legend item. */
@Composable
fun RingLegend(label: String, value: String, color: Color) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(
            modifier = Modifier
                .size(10.dp)
                .clip(RoundedCornerShape(50))
                .background(color)
        )
        Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f))
        Text(value, style = MaterialTheme.typography.labelLarge)
    }
}
