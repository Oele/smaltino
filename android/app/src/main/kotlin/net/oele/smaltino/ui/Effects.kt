package net.oele.smaltino.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Paint
import android.provider.Settings
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.random.Random
import net.oele.smaltino.core.Effect

/**
 * Animations over the conversation, as Element has them: confetti,
 * fireworks, snow and hearts, and two of smaltino's own, balloons and soap bubbles. Which one a
 * message asks for is the core's to say (TimelineItem's `effect`); the conversation plays it
 * when the message arrives while it is open. Drawn over the messages, for the eye only. The
 * web client draws the same ones the same way (web/src/effects.ts), in the same measures
 * (here in dp).
 *
 * They can be switched off in the settings, and are off by themselves where the phone does
 * without animations.
 */
object Effects {
    private fun kept(context: Context) = context.getSharedPreferences("effects", Context.MODE_PRIVATE)

    /** Whether they are switched on in the settings (they are unless switched off). */
    var on by mutableStateOf(true)
        private set

    /** Reads what was chosen before; called once, when the app starts. */
    fun load(context: Context) {
        on = kept(context).getBoolean("on", true)
    }

    fun choose(context: Context, on: Boolean) {
        this.on = on
        kept(context).edit().putBoolean("on", on).apply()
    }

    /** Those that were played, in turn: for the tests, which cannot catch one while it moves. */
    val played: MutableList<Effect> = java.util.Collections.synchronizedList(mutableListOf())

    /** Whether one is played now: switched on, and the phone has not done away with animations. */
    fun wanted(context: Context): Boolean =
        on && Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) != 0f
}

/** An effect to be played: a new one each time, so that the same effect twice plays twice. */
class Playing(val effect: Effect)

/** How long each lasts at most, in seconds; the last part of that it fades out. */
private fun lasts(effect: Effect) = when (effect) {
    Effect.CONFETTI, Effect.FIREWORKS, Effect.HEARTS -> 4.5f
    Effect.SNOW -> 6f
    Effect.BALLOONS, Effect.BUBBLES -> 7f
}
private const val FADES = 0.8f
private const val TAU = (2 * PI).toFloat()

/** An effect over what lies under it (the messages); [onDone] once it is over. */
@Composable
fun EffectLayer(playing: Playing?, onDone: () -> Unit, modifier: Modifier = Modifier) {
    val shown = playing ?: return
    val density = LocalDensity.current.density
    BoxWithConstraints(modifier) {
        val w = constraints.maxWidth / density
        val h = constraints.maxHeight / density
        val scene = remember(shown) { sceneOf(shown.effect, w, h) }
        var t by remember(shown) { mutableFloatStateOf(0f) }
        LaunchedEffect(shown) {
            // A frame at a time, timed by the clock on the wall: the frames' own time is
            // the same in the app, but runs ahead in the tests.
            Effects.played += shown.effect
            if (Effects.played.size > 20) Effects.played.removeAt(0)
            val begun = System.nanoTime()
            while (t < lasts(shown.effect) && !scene.over) {
                withFrameNanos { }
                t = (System.nanoTime() - begun) / 1e9f
            }
            onDone()
        }
        // (Kept within the messages: what rises from below starts out of sight.)
        Canvas(Modifier.fillMaxSize().clipToBounds()) {
            withTransform({ scale(density, density, Offset.Zero) }) {
                with(scene) { frame(t, ((lasts(shown.effect) - t) / FADES).coerceIn(0f, 1f)) }
            }
        }
    }
}

private fun sceneOf(effect: Effect, w: Float, h: Float): Scene = when (effect) {
    Effect.CONFETTI -> Confetti(w, h)
    Effect.FIREWORKS -> Fireworks(w, h)
    Effect.SNOW -> Snow(w, h)
    Effect.HEARTS -> Hearts(w, h)
    Effect.BALLOONS -> Balloons(w, h)
    Effect.BUBBLES -> Bubbles(w, h)
}

/** What moves in an effect: moved on to `t` seconds, `dt` after the last, and drawn; false once it is over. */
private abstract class Scene {
    private var last = 0f
    var over = false
        private set

    fun DrawScope.frame(t: Float, alpha: Float) {
        val dt = (t - last).coerceIn(0f, 0.05f)
        last = t
        if (!draw(t, dt, alpha)) over = true
    }

    abstract fun DrawScope.draw(t: Float, dt: Float, alpha: Float): Boolean
}

private fun rand(from: Float, to: Float) = from + Random.nextFloat() * (to - from)
private val BRIGHT = listOf(0xFFFF4D6D, 0xFFFFB703, 0xFF06D6A0, 0xFF118AB2, 0xFF8338EC, 0xFFFF7F11, 0xFF3A86FF, 0xFFF15BB5).map { Color(it) }

/** A picture drawn once and then drawn at any size: an emoji, or a shape of its own. */
private fun sprite(size: Int, draw: android.graphics.Canvas.(Float) -> Unit): ImageBitmap {
    val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
    android.graphics.Canvas(bitmap).draw(size.toFloat())
    return bitmap.asImageBitmap()
}

private fun emoji(glyph: String) = sprite(96) { size ->
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textSize = size * 0.8f
        textAlign = Paint.Align.CENTER
    }
    val metrics = paint.fontMetrics
    drawText(glyph, size / 2, size / 2 - (metrics.ascent + metrics.descent) / 2, paint)
}

/** A sprite drawn at (x, y), as its middle, `size` across, turned by `turn` degrees. */
private fun DrawScope.drawSprite(image: ImageBitmap, x: Float, y: Float, size: Float, alpha: Float, turn: Float = 0f) {
    withTransform({
        translate(x, y)
        if (turn != 0f) rotate(turn, Offset.Zero)
    }) {
        val across = size.roundToInt().coerceAtLeast(1)
        drawImage(
            image,
            dstOffset = IntOffset(-across / 2, -across / 2),
            dstSize = IntSize(across, across),
            alpha = alpha,
        )
    }
}

/** Paper of every colour, falling from above and turning as it falls. */
private class Confetti(w: Float, private val h: Float) : Scene() {
    private class Bit(var x: Float, var y: Float, val vx: Float, var vy: Float, val long: Float, var turn: Float, val turning: Float, var tilt: Float, val tilting: Float, val colour: Color)

    private val bits = List(min(240, (w * h / 2200).roundToInt())) {
        Bit(rand(0f, w), rand(-h * 0.7f, -10f), rand(-50f, 50f), rand(70f, 190f), rand(7f, 12f), rand(0f, TAU), rand(-7f, 7f), rand(0f, TAU), rand(3f, 9f), BRIGHT.random())
    }

    override fun DrawScope.draw(t: Float, dt: Float, alpha: Float): Boolean {
        for (bit in bits) {
            bit.vy = min(bit.vy + 90 * dt, 260f)
            bit.x += (bit.vx + sin(t * 2 + bit.tilt) * 30) * dt
            bit.y += bit.vy * dt
            bit.turn += bit.turning * dt
            bit.tilt += bit.tilting * dt
            withTransform({
                translate(bit.x, bit.y)
                rotate(bit.turn * 180 / PI.toFloat(), Offset.Zero)
                scale(1f, cos(bit.tilt), Offset.Zero)
            }) {
                drawRect(bit.colour, Offset(-bit.long / 2, -bit.long / 4), Size(bit.long, bit.long / 2), alpha)
            }
        }
        return bits.any { it.y < h + 20 }
    }
}

/** Rockets that rise from below and burst into sparks that fall and fade, each a short streak. */
private class Fireworks(w: Float, private val h: Float) : Scene() {
    private class Rocket(val at: Float, val x: Float, val top: Float, val hue: Float, var burst: Boolean = false)
    private class Spark(var x: Float, var y: Float, var vx: Float, var vy: Float, var life: Float, val colour: Color)

    private val rockets = List(max(4, (w / 140).roundToInt())) { i ->
        Rocket(i * 0.45f + rand(0f, 0.3f), rand(w * 0.12f, w * 0.88f), rand(h * 0.12f, h * 0.45f), rand(0f, 360f))
    }
    private val sparks = mutableListOf<Spark>()

    override fun DrawScope.draw(t: Float, dt: Float, alpha: Float): Boolean {
        for (rocket in rockets) {
            if (rocket.burst || t < rocket.at) continue
            val rise = (t - rocket.at) / 0.8f
            val y = h - (h - rocket.top) * min(1f, rise * (2 - rise))
            if (rise >= 1) {
                rocket.burst = true
                repeat(70) {
                    val angle = rand(0f, TAU)
                    val speed = rand(40f, 230f)
                    val hue = (rocket.hue + rand(-25f, 25f)).mod(360f)
                    sparks += Spark(rocket.x, y, cos(angle) * speed, sin(angle) * speed, rand(1.1f, 1.7f), Color.hsl(hue, 0.95f, 0.58f))
                }
            } else {
                drawLine(Color.hsl(rocket.hue, 0.9f, 0.7f), Offset(rocket.x, y + 14), Offset(rocket.x, y), 3f, StrokeCap.Round, alpha = alpha)
            }
        }
        for (spark in sparks) {
            if (spark.life <= 0) continue
            spark.life -= dt
            spark.vx *= 0.985f
            spark.vy = spark.vy * 0.985f + 110 * dt
            spark.x += spark.vx * dt
            spark.y += spark.vy * dt
            drawLine(
                spark.colour,
                Offset(spark.x - spark.vx * 0.06f, spark.y - spark.vy * 0.06f),
                Offset(spark.x, spark.y),
                2.4f,
                StrokeCap.Round,
                alpha = alpha * spark.life.coerceIn(0f, 1f),
            )
        }
        return rockets.any { !it.burst } || sparks.any { it.life > 0 }
    }
}

/**
 * Flakes that drift down, swaying and turning, nearer ones larger and faster: six arms in
 * white over the same in a greyish blue, to be seen on white as on black.
 */
private class Snow(w: Float, private val h: Float) : Scene() {
    private class Flake(val x: Float, var y: Float, val size: Float, val fall: Float, val sway: Float, val turning: Float)

    private val flake = sprite(96) { size ->
        val c = size / 2
        val r = size * 0.42f
        fun arms(width: Float, colour: Int) {
            val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.STROKE
                strokeWidth = width
                strokeCap = Paint.Cap.ROUND
                color = colour
            }
            for (n in 0 until 6) {
                val angle = n * PI / 3
                drawLine(c, c, c + cos(angle).toFloat() * r, c + sin(angle).toFloat() * r, paint)
                val bx = c + cos(angle).toFloat() * r * 0.55f
                val by = c + sin(angle).toFloat() * r * 0.55f
                for (side in listOf(-1, 1)) {
                    val branch = angle + side * PI / 4
                    drawLine(bx, by, bx + cos(branch).toFloat() * r * 0.3f, by + sin(branch).toFloat() * r * 0.3f, paint)
                }
            }
        }
        arms(size * 0.12f, android.graphics.Color.argb(140, 90, 130, 185))
        arms(size * 0.05f, android.graphics.Color.argb(250, 255, 255, 255))
    }
    private val flakes = List(min(140, (w * h / 4000).roundToInt())) {
        val near = rand(0.4f, 1f)
        Flake(rand(0f, w), rand(-h, 0f), 8 + near * 16, 30 + near * 70, rand(0f, TAU), rand(-1f, 1f))
    }

    override fun DrawScope.draw(t: Float, dt: Float, alpha: Float): Boolean {
        for (one in flakes) {
            one.y += one.fall * dt
            val x = one.x + sin(t * 1.3f + one.sway) * 18
            drawSprite(flake, x, one.y, one.size, alpha, (one.sway + t * one.turning) * 180 / PI.toFloat())
        }
        return flakes.any { it.y < h + 20 }
    }
}

/** Hearts that rise from the bottom, swaying, and fade as they near the top. */
private class Hearts(w: Float, private val h: Float) : Scene() {
    private class Heart(val x: Float, val at: Float, val size: Float, val rise: Float, val sway: Float, val kind: ImageBitmap)

    private val kinds = listOf("💖", "💝", "❤️", "💕").map(::emoji)
    private val hearts = List(max(18, (w / 22).roundToInt())) {
        Heart(rand(0f, w), rand(0f, 2.2f), rand(22f, 46f), rand(110f, 210f), rand(0f, TAU), kinds.random())
    }

    override fun DrawScope.draw(t: Float, dt: Float, alpha: Float): Boolean {
        var going = false
        for (heart in hearts) {
            if (t < heart.at) {
                going = true
                continue
            }
            val y = h + heart.size - (t - heart.at) * heart.rise
            if (y < -heart.size) continue
            going = true
            val x = heart.x + sin((t - heart.at) * 2 + heart.sway) * 22
            drawSprite(heart.kind, x, y, heart.size, alpha * (y / (h * 0.35f)).coerceIn(0f, 1f))
        }
        return going
    }
}

/** Balloons in bright colours that rise from below the conversation and out at the top, each on its string. */
private class Balloons(w: Float, private val h: Float) : Scene() {
    private class Balloon(val x: Float, val at: Float, val size: Float, val rise: Float, val sway: Float, val colour: Color)

    private val balloons = List(max(8, (w / 55).roundToInt())) {
        Balloon(rand(w * 0.05f, w * 0.95f), rand(0f, 2.5f), rand(56f, 92f), rand(80f, 140f), rand(0f, TAU), BRIGHT.random())
    }
    private val string = Color(0xCC787878)

    override fun DrawScope.draw(t: Float, dt: Float, alpha: Float): Boolean {
        var going = false
        for (balloon in balloons) {
            val y = h + balloon.size - max(0f, t - balloon.at) * balloon.rise
            if (y < -balloon.size * 1.6f) continue
            going = true
            if (t < balloon.at) continue
            val lean = sin((t - balloon.at) * 1.4f + balloon.sway)
            val x = balloon.x + lean * 14
            val r = balloon.size * 0.36f
            val knot = y + balloon.size * 0.18f
            drawPath(
                Path().apply {
                    moveTo(x, knot)
                    quadraticTo(x - lean * 12, knot + balloon.size * 0.45f, x + lean * 4, knot + balloon.size * 0.9f)
                },
                string,
                alpha,
                Stroke(1f),
            )
            drawOval(
                Brush.radialGradient(
                    0f to Color.White.copy(alpha = 0.85f),
                    0.25f to balloon.colour,
                    1f to balloon.colour,
                    center = Offset(x - r * 0.35f, y - r * 0.4f),
                    radius = r * 1.1f,
                ),
                Offset(x - r * 0.86f, y - r),
                Size(r * 1.72f, r * 2),
                alpha,
            )
            drawPath(
                Path().apply {
                    moveTo(x, y + r * 0.95f)
                    lineTo(x - r * 0.14f, y + r * 1.18f)
                    lineTo(x + r * 0.14f, y + r * 1.18f)
                    close()
                },
                balloon.colour,
                alpha,
            )
        }
        return going
    }
}

/** Soap bubbles that float up, wobbling, and each burst somewhere on the way. */
private class Bubbles(w: Float, private val h: Float) : Scene() {
    private class Bubble(val x: Float, val at: Float, val size: Float, val rise: Float, val sway: Float, val bursts: Float, var burst: Float? = null)

    private val bubbles = List(max(12, (w / 40).roundToInt())) {
        Bubble(rand(0f, w), rand(0f, 3f), rand(26f, 70f), rand(60f, 120f), rand(0f, TAU), rand(h * 0.08f, h * 0.7f))
    }
    private val edge = Color(130, 180, 240).copy(alpha = 0.9f)

    override fun DrawScope.draw(t: Float, dt: Float, alpha: Float): Boolean {
        var going = false
        for (one in bubbles) {
            if (t < one.at) {
                going = true
                continue
            }
            val y = h + one.size - (t - one.at) * one.rise
            val x = one.x + sin((t - one.at) * 1.6f + one.sway) * 16
            if (one.burst == null && y <= one.bursts) one.burst = t
            val burst = one.burst
            if (burst == null) {
                going = true
                val r = one.size * 0.46f
                val wobble = 1 + sin(t * 6 + one.sway) * 0.04f
                withTransform({ scale(wobble, 1f, Offset(x, y)) }) {
                    drawCircle(
                        Brush.radialGradient(
                            0f to Color(180, 220, 255).copy(alpha = 0.06f),
                            0.6f to Color(180, 220, 255).copy(alpha = 0.06f),
                            0.9f to Color(150, 200, 255).copy(alpha = 0.28f),
                            0.968f to Color(255, 170, 230).copy(alpha = 0.55f),
                            1f to Color(120, 180, 255).copy(alpha = 0.75f),
                            center = Offset(x, y),
                            radius = r,
                        ),
                        r,
                        Offset(x, y),
                        alpha,
                    )
                    withTransform({ rotate(-45f, Offset(x - r * 0.38f, y - r * 0.42f)) }) {
                        drawOval(
                            Color.White.copy(alpha = 0.85f),
                            Offset(x - r * 0.38f - r * 0.18f, y - r * 0.42f - r * 0.1f),
                            Size(r * 0.36f, r * 0.2f),
                            alpha,
                        )
                    }
                }
                continue
            }
            // Bursting: a ring that widens and fades, and a few drops flung out.
            val since = t - burst
            if (since > 0.35f) continue
            going = true
            val fading = alpha * (1 - since / 0.35f)
            drawCircle(edge, one.size / 2 * (1 + since * 2), Offset(x, one.bursts), fading, Stroke(1.5f))
            for (n in 0 until 6) {
                val angle = n / 6f * TAU + one.sway
                val reach = one.size / 2 + since * 140
                drawCircle(edge, 1.8f, Offset(x + cos(angle) * reach, one.bursts + sin(angle) * reach), fading)
            }
        }
        return going
    }
}
