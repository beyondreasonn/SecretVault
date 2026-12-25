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
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Unified SecretVault mark: three-facet violet gem with an ink keyhole. */
@Composable
fun GemLogo(modifier: Modifier = Modifier.size(84.dp)) {
    Canvas(modifier = modifier) {
        val side = minOf(size.width, size.height)
        val scale = side / 108f
        val ox = (size.width - side) / 2f
        val oy = (size.height - side) / 2f
        fun point(x: Float, y: Float) = Offset(ox + x * scale, oy + y * scale)
        fun poly(vararg coords: Pair<Float, Float>) = Path().apply {
            coords.forEachIndexed { index, (x, y) ->
                val p = point(x, y)
                if (index == 0) moveTo(p.x, p.y) else lineTo(p.x, p.y)
            }
            close()
        }
        drawPath(
            poly(54f to 26f, 32f to 39f, 32f to 65f, 54f to 80f),
            color = Color(0xFF9F8CF5),
        )
        drawPath(
            poly(54f to 26f, 76f to 39f, 76f to 65f, 54f to 80f),
            color = Color(0xFF5B4BD6),
        )
        drawPath(
            poly(54f to 26f, 76f to 39f, 54f to 50f, 32f to 39f),
            color = Color(0xFFE4DEFF),
        )
        val seamStart = point(54f, 50f)
        val seamEnd = point(54f, 80f)
        drawLine(
            color = Color.White.copy(alpha = 0.20f),
            start = seamStart,
            end = seamEnd,
            strokeWidth = 1.1f * scale,
            cap = StrokeCap.Round,
        )
        // Same keyhole outline as ic_launcher_* and ic_stat_vault.
        val k = { x: Float, y: Float -> point(x, y) }
        val keyhole = Path().apply {
            val a = k(54f, 45.9f); moveTo(a.x, a.y)
            val b1 = k(56.54f, 45.9f); val b2 = k(58.6f, 47.96f); val b = k(58.6f, 50.5f)
            cubicTo(b1.x, b1.y, b2.x, b2.y, b.x, b.y)
            val c1 = k(58.6f, 52.46f); val c2 = k(57.37f, 54.13f); val c = k(55.6f, 54.83f)
            cubicTo(c1.x, c1.y, c2.x, c2.y, c.x, c.y)
            val d = k(56.5f, 65f); lineTo(d.x, d.y)
            val e1 = k(56.5f, 66.38f); val e2 = k(55.38f, 67.5f); val e = k(54f, 67.5f)
            cubicTo(e1.x, e1.y, e2.x, e2.y, e.x, e.y)
            val f1 = k(52.62f, 67.5f); val f2 = k(51.5f, 66.38f); val f = k(51.5f, 65f)
            cubicTo(f1.x, f1.y, f2.x, f2.y, f.x, f.y)
            val g = k(52.4f, 54.83f); lineTo(g.x, g.y)
            val h1 = k(50.63f, 54.13f); val h2 = k(49.4f, 52.46f); val h = k(49.4f, 50.5f)
            cubicTo(h1.x, h1.y, h2.x, h2.y, h.x, h.y)
            val i1 = k(49.4f, 47.96f); val i2 = k(51.46f, 45.9f); val i = k(54f, 45.9f)
            cubicTo(i1.x, i1.y, i2.x, i2.y, i.x, i.y)
            close()
        }
        drawPath(keyhole, color = Color(0xFF0A0A0E))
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
                fontSize = fontSize,
                fontWeight = FontWeight.ExtraBold,
                color = VioletBright,
            ),
        )
    }
}

/** Minimal flat mountain artwork used on onboarding and document headers. */
@Composable
fun AuroraMountains(
    modifier: Modifier = Modifier
        .fillMaxWidth()
        .height(190.dp),
) {
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(SvRadius.pane))
            .background(Color(0xFF121119)),
    ) {
        Canvas(Modifier.fillMaxWidth().height(190.dp)) {
            val w = size.width
            val h = size.height
            // Muted moon accent.
            drawCircle(
                color = Color(0xFFE8C36A).copy(alpha = 0.85f),
                radius = w * 0.045f,
                center = Offset(w * 0.78f, h * 0.26f),
            )
            // Distant ridge.
            val far = Path().apply {
                moveTo(0f, h * 0.80f)
                lineTo(w * 0.14f, h * 0.58f)
                lineTo(w * 0.28f, h * 0.70f)
                lineTo(w * 0.44f, h * 0.46f)
                lineTo(w * 0.58f, h * 0.64f)
                lineTo(w * 0.72f, h * 0.50f)
                lineTo(w * 0.86f, h * 0.66f)
                lineTo(w, h * 0.56f)
                lineTo(w, h)
                lineTo(0f, h)
                close()
            }
            drawPath(far, color = Color(0xFF2A263C))
            // Mid ridge.
            val mid = Path().apply {
                moveTo(0f, h * 0.92f)
                lineTo(w * 0.18f, h * 0.72f)
                lineTo(w * 0.34f, h * 0.84f)
                lineTo(w * 0.52f, h * 0.62f)
                lineTo(w * 0.68f, h * 0.82f)
                lineTo(w * 0.82f, h * 0.70f)
                lineTo(w, h * 0.86f)
                lineTo(w, h)
                lineTo(0f, h)
                close()
            }
            drawPath(mid, color = Color(0xFF1E1B2D))
            // Foreground ridge.
            val front = Path().apply {
                moveTo(0f, h)
                lineTo(0f, h * 0.90f)
                lineTo(w * 0.22f, h * 0.82f)
                lineTo(w * 0.42f, h * 0.94f)
                lineTo(w * 0.62f, h * 0.84f)
                lineTo(w * 0.80f, h * 0.96f)
                lineTo(w, h * 0.88f)
                lineTo(w, h)
                close()
            }
            drawPath(front, color = Color(0xFF15131F))
        }
    }
}

/** Flat rocket-over-mountains hero for Project screens. */
@Composable
fun RocketHero(modifier: Modifier = Modifier.fillMaxWidth().height(190.dp)) {
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(SvRadius.pane))
            .background(Color(0xFF121119)),
    ) {
        Canvas(Modifier.fillMaxWidth().height(190.dp)) {
            val w = size.width
            val h = size.height
            // Small orbiting accent.
            val planet = Offset(w * 0.82f, h * 0.25f)
            drawCircle(color = Color(0xFF9F8CF5), radius = w * 0.055f, center = planet)
            drawOval(
                color = Color(0xFFC7BFFF).copy(alpha = 0.6f),
                topLeft = Offset(planet.x - w * 0.09f, planet.y - w * 0.026f),
                size = Size(w * 0.18f, w * 0.052f),
                style = Stroke(width = 1.6.dp.toPx()),
            )
            // Mountains.
            val ridge = Path().apply {
                moveTo(0f, h)
                lineTo(0f, h * 0.86f)
                lineTo(w * 0.16f, h * 0.68f)
                lineTo(w * 0.32f, h * 0.82f)
                lineTo(w * 0.50f, h * 0.60f)
                lineTo(w * 0.66f, h * 0.82f)
                lineTo(w * 0.84f, h * 0.66f)
                lineTo(w, h * 0.82f)
                lineTo(w, h)
                close()
            }
            drawPath(ridge, color = Color(0xFF211D30))
            // Rocket.
            val cx = w * 0.42f
            val cy = h * 0.46f
            rotate(degrees = 38f, pivot = Offset(cx, cy)) {
                val flame = Path().apply {
                    moveTo(cx - 10.dp.toPx(), cy + 34.dp.toPx())
                    lineTo(cx, cy + 70.dp.toPx())
                    lineTo(cx + 10.dp.toPx(), cy + 34.dp.toPx())
                    close()
                }
                drawPath(flame, color = Amber.copy(alpha = 0.85f))
                val fin = { x: Float ->
                    Path().apply {
                        moveTo(cx + x * 16.dp.toPx(), cy + 20.dp.toPx())
                        lineTo(cx + x * 34.dp.toPx(), cy + 44.dp.toPx())
                        lineTo(cx + x * 14.dp.toPx(), cy + 34.dp.toPx())
                        close()
                    }
                }
                drawPath(fin(-1f), color = Color(0xFF5B4BD6))
                drawPath(fin(1f), color = Color(0xFF5B4BD6))
                val body = Path().apply {
                    moveTo(cx, cy - 56.dp.toPx())
                    cubicTo(cx + 26.dp.toPx(), cy - 30.dp.toPx(), cx + 22.dp.toPx(), cy + 8.dp.toPx(), cx + 12.dp.toPx(), cy + 36.dp.toPx())
                    lineTo(cx - 12.dp.toPx(), cy + 36.dp.toPx())
                    cubicTo(cx - 22.dp.toPx(), cy + 8.dp.toPx(), cx - 26.dp.toPx(), cy - 30.dp.toPx(), cx, cy - 56.dp.toPx())
                    close()
                }
                drawPath(body, color = Color(0xFFEDE9F7))
                val nose = Path().apply {
                    moveTo(cx, cy - 56.dp.toPx())
                    cubicTo(cx + 17.dp.toPx(), cy - 40.dp.toPx(), cx + 20.dp.toPx(), cy - 24.dp.toPx(), cx + 20.dp.toPx(), cy - 16.dp.toPx())
                    lineTo(cx - 20.dp.toPx(), cy - 16.dp.toPx())
                    cubicTo(cx - 20.dp.toPx(), cy - 24.dp.toPx(), cx - 17.dp.toPx(), cy - 40.dp.toPx(), cx, cy - 56.dp.toPx())
                    close()
                }
                drawPath(nose, color = Violet)
                drawCircle(Color(0xFF17171D), radius = 13.dp.toPx(), center = Offset(cx, cy - 12.dp.toPx()))
                drawCircle(Cyan, radius = 9.dp.toPx(), center = Offset(cx, cy - 12.dp.toPx()))
                drawCircle(Color.White.copy(alpha = 0.55f), radius = 3.dp.toPx(), center = Offset(cx - 3.dp.toPx(), cy - 15.dp.toPx()))
                drawLine(
                    Color.White.copy(alpha = 0.45f),
                    Offset(cx - 13.dp.toPx(), cy + 6.dp.toPx()),
                    Offset(cx - 8.dp.toPx(), cy + 26.dp.toPx()),
                    strokeWidth = 2.4.dp.toPx(),
                    cap = StrokeCap.Round,
                )
            }
        }
    }
}

/** Flat shield + padlock illustration for Security settings. */
@Composable
fun ShieldIllustration(modifier: Modifier = Modifier.size(124.dp)) {
    val badge = Violet.copy(alpha = 0.12f)
    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val cx = w / 2f
        drawCircle(color = badge, radius = w * 0.48f, center = Offset(cx, h * 0.50f))
        val shield = Path().apply {
            moveTo(cx, h * 0.08f)
            lineTo(w * 0.84f, h * 0.20f)
            lineTo(w * 0.79f, h * 0.56f)
            cubicTo(w * 0.75f, h * 0.76f, w * 0.61f, h * 0.88f, cx, h * 0.95f)
            cubicTo(w * 0.39f, h * 0.88f, w * 0.25f, h * 0.76f, w * 0.21f, h * 0.56f)
            lineTo(w * 0.16f, h * 0.20f)
            close()
        }
        drawPath(shield, color = VioletDeep.copy(alpha = 0.55f))
        drawPath(shield, color = VioletBright.copy(alpha = 0.85f), style = Stroke(width = 2.4.dp.toPx()))
        val lockTop = h * 0.36f
        drawArc(
            color = VioletBright,
            startAngle = 180f,
            sweepAngle = 180f,
            useCenter = false,
            topLeft = Offset(cx - 13.dp.toPx(), lockTop),
            size = Size(26.dp.toPx(), 28.dp.toPx()),
            style = Stroke(width = 5.dp.toPx(), cap = StrokeCap.Round),
        )
        drawRoundRect(
            color = Color(0xFFEDE9F7),
            topLeft = Offset(cx - 18.dp.toPx(), h * 0.48f),
            size = Size(36.dp.toPx(), 28.dp.toPx()),
            cornerRadius = CornerRadius(7.dp.toPx()),
        )
        drawCircle(Color(0xFF2A2440), radius = 4.dp.toPx(), center = Offset(cx, h * 0.60f))
        drawRoundRect(
            color = Color(0xFF2A2440),
            topLeft = Offset(cx - 1.5.dp.toPx(), h * 0.60f),
            size = Size(3.dp.toPx(), 7.dp.toPx()),
            cornerRadius = CornerRadius(1.5.dp.toPx()),
        )
    }
}

/** Flat local-device transfer illustration (no cloud syncing implied). */
@Composable
fun LocalTransferIllustration(modifier: Modifier = Modifier.size(150.dp)) {
    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val cx = w / 2f
        val cy = h / 2f
        drawCircle(color = Violet.copy(alpha = 0.10f), radius = w * 0.48f, center = Offset(cx, cy))
        drawArc(
            color = Violet.copy(alpha = 0.65f),
            startAngle = -70f,
            sweepAngle = 300f,
            useCenter = false,
            topLeft = Offset(cx - w * 0.37f, cy - w * 0.37f),
            size = Size(w * 0.74f, w * 0.74f),
            style = Stroke(width = 3.dp.toPx(), cap = StrokeCap.Round),
        )
        drawRoundRect(
            color = Color(0xFF262040),
            topLeft = Offset(cx - w * 0.16f, cy - h * 0.26f),
            size = Size(w * 0.32f, h * 0.52f),
            cornerRadius = CornerRadius(14.dp.toPx()),
        )
        drawRoundRect(
            color = VioletBright.copy(alpha = 0.85f),
            topLeft = Offset(cx - w * 0.16f, cy - h * 0.26f),
            size = Size(w * 0.32f, h * 0.52f),
            cornerRadius = CornerRadius(14.dp.toPx()),
            style = Stroke(width = 2.dp.toPx()),
        )
        drawRoundRect(
            color = Violet,
            topLeft = Offset(cx - w * 0.10f, cy - h * 0.19f),
            size = Size(w * 0.20f, h * 0.06f),
            cornerRadius = CornerRadius(3.dp.toPx()),
        )
        drawCircle(color = Mint, radius = w * 0.11f, center = Offset(cx, cy + h * 0.02f))
        drawLine(
            Color(0xFF062B1C),
            Offset(cx - w * 0.048f, cy + h * 0.02f),
            Offset(cx - w * 0.012f, cy + h * 0.055f),
            strokeWidth = 3.dp.toPx(),
            cap = StrokeCap.Round,
        )
        drawLine(
            Color(0xFF062B1C),
            Offset(cx - w * 0.012f, cy + h * 0.055f),
            Offset(cx + w * 0.055f, cy - h * 0.02f),
            strokeWidth = 3.dp.toPx(),
            cap = StrokeCap.Round,
        )
        drawCircle(Color(0xFF262040), radius = w * 0.075f, center = Offset(cx + w * 0.24f, cy - h * 0.20f))
        drawCircle(Color(0xFFEDE9F7), radius = w * 0.034f, center = Offset(cx + w * 0.24f, cy - h * 0.205f))
        drawRoundRect(
            color = Color(0xFFEDE9F7),
            topLeft = Offset(cx + w * 0.205f, cy - h * 0.205f),
            size = Size(w * 0.07f, w * 0.058f),
            cornerRadius = CornerRadius(3.dp.toPx()),
        )
    }
}

/** Flat crown artwork for the Account promo card. */
@Composable
fun CrownIllustration(modifier: Modifier = Modifier.size(84.dp)) {
    val badge = VioletPink.copy(alpha = 0.14f)
    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val cx = w / 2f
        drawCircle(color = badge, radius = w * 0.48f, center = Offset(cx, h * 0.48f))
        val crown = Path().apply {
            moveTo(w * 0.18f, h * 0.68f)
            lineTo(w * 0.12f, h * 0.32f)
            lineTo(w * 0.34f, h * 0.50f)
            lineTo(cx, h * 0.20f)
            lineTo(w * 0.66f, h * 0.50f)
            lineTo(w * 0.88f, h * 0.32f)
            lineTo(w * 0.82f, h * 0.68f)
            close()
        }
        drawPath(crown, color = Violet)
        drawRoundRect(
            color = VioletBright,
            topLeft = Offset(w * 0.18f, h * 0.70f),
            size = Size(w * 0.64f, h * 0.10f),
            cornerRadius = CornerRadius(5.dp.toPx()),
        )
        listOf(0.12f to 0.32f, 0.5f to 0.20f, 0.88f to 0.32f).forEach { (x, y) ->
            drawCircle(Gold, radius = 3.4.dp.toPx(), center = Offset(w * x, h * y))
        }
        listOf(0.34f to 0.64f, 0.5f to 0.64f, 0.66f to 0.64f).forEach { (x, y) ->
            drawCircle(Color(0xFF2A2440), radius = 2.6.dp.toPx(), center = Offset(w * x, h * y))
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
    val track = MaterialTheme.colorScheme.surfaceContainerHigh
    Box(modifier = modifier, contentAlignment = Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val stroke = 18.dp.toPx()
            val inset = stroke / 2f + 4.dp.toPx()
            val arcSize = Size(size.width - inset * 2f, size.height - inset * 2f)
            val topLeft = Offset(inset, inset)
            drawArc(
                color = track,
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
                        color = color,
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
