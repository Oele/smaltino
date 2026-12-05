// Animations over the conversation, as Element has them: confetti,
// fireworks, snow and hearts, and two of smaltino's own, balloons and soap bubbles. Which one
// a message asks for is the core's to say (TimelineItem's `effect`: an emoji in its text,
// or one of Element's message types for them); RoomView plays it when the message arrives
// while the conversation is open. Drawn on a canvas laid over the messages that lets every
// touch and click through and is not read out. The Android app draws the same ones the
// same way (ui/Effects.kt).
//
// They can be switched off in the settings, and are off by themselves where the browser
// asks for less motion.

import type { Effect } from "./core";

const KEY = "smaltino.effects";

/** Whether effects are played: unless switched off here, or less motion is asked for. */
export function effectsWanted(): boolean {
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return false;
  return effectsOn();
}

/** Whether effects are switched on in the settings (they are unless switched off). */
export function effectsOn(): boolean {
  try {
    return localStorage.getItem(KEY) !== "off";
  } catch {
    return true;
  }
}

export function chooseEffects(on: boolean): void {
  try {
    if (on) localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, "off");
  } catch {
    // Not kept, then.
  }
}

/** One frame of an effect: draws it at `t` seconds, `dt` after the last; false once it is over. */
type Frame = (ctx: CanvasRenderingContext2D, t: number, dt: number) => boolean;

const rand = (from: number, to: number) => from + Math.random() * (to - from);
const pick = <T>(of: T[]): T => of[Math.floor(Math.random() * of.length)]!;
const BRIGHT = ["#ff4d6d", "#ffb703", "#06d6a0", "#118ab2", "#8338ec", "#ff7f11", "#3a86ff", "#f15bb5"];

/** How long each lasts at most, in seconds; the last part of that it fades out. */
const LASTS: Record<Effect, number> = { confetti: 4.5, fireworks: 4.5, snow: 6, hearts: 4.5, balloons: 7, bubbles: 7 };
const FADES = 0.8;

let playing: { stop: () => void } | undefined;

/** Plays an effect over `over` (the messages), in place of any that is playing. */
export function playEffect(effect: Effect, over: HTMLElement): void {
  playing?.stop();
  const box = over.getBoundingClientRect();
  if (box.width < 50 || box.height < 50) return;
  const canvas = document.createElement("canvas");
  canvas.className = "effect";
  canvas.setAttribute("aria-hidden", "true");
  canvas.dataset.effect = effect;
  Object.assign(canvas.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px` });
  const ratio = window.devicePixelRatio || 1;
  canvas.width = Math.round(box.width * ratio);
  canvas.height = Math.round(box.height * ratio);
  document.body.append(canvas);
  const ctx = canvas.getContext("2d");
  if (!ctx) return canvas.remove();
  const frame = SCENES[effect](box.width, box.height);
  let begun: number | undefined;
  let last = 0;
  let asked = 0;
  const stop = () => {
    cancelAnimationFrame(asked);
    canvas.remove();
    if (playing?.stop === stop) playing = undefined;
  };
  const step = (now: number) => {
    begun ??= now;
    const t = (now - begun) / 1000;
    const dt = Math.min(0.05, t - last);
    last = t;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, box.width, box.height);
    ctx.globalAlpha = Math.max(0, Math.min(1, (LASTS[effect] - t) / FADES));
    if (!frame(ctx, t, dt) || t > LASTS[effect]) return stop();
    asked = requestAnimationFrame(step);
  };
  asked = requestAnimationFrame(step);
  playing = { stop };
}

/** Ends the effect that is playing, if one is: its conversation was left. */
export function stopEffect(): void {
  playing?.stop();
}

/** A picture drawn once and then drawn at any size: an emoji, or a shape of its own. */
function sprite(size: number, draw: (ctx: CanvasRenderingContext2D, size: number) => void): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (ctx) draw(ctx, size);
  return canvas;
}

const emoji = (glyph: string) =>
  sprite(72, (ctx, size) => {
    ctx.font = `${size * 0.8}px "Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji", sans-serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(glyph, size / 2, size / 2 + size * 0.05);
  });

const SCENES: Record<Effect, (w: number, h: number) => Frame> = {
  // Paper of every colour, falling from above and turning as it falls.
  confetti(w, h) {
    const bits = Array.from({ length: Math.round(Math.min(240, (w * h) / 2200)) }, () => ({
      x: rand(0, w),
      y: rand(-h * 0.7, -10),
      vx: rand(-50, 50),
      vy: rand(70, 190),
      long: rand(7, 12),
      turn: rand(0, Math.PI * 2),
      turning: rand(-7, 7),
      tilt: rand(0, Math.PI * 2),
      tilting: rand(3, 9),
      colour: pick(BRIGHT),
    }));
    return (ctx, t, dt) => {
      for (const bit of bits) {
        bit.vy = Math.min(bit.vy + 90 * dt, 260);
        bit.x += (bit.vx + Math.sin(t * 2 + bit.tilt) * 30) * dt;
        bit.y += bit.vy * dt;
        bit.turn += bit.turning * dt;
        bit.tilt += bit.tilting * dt;
        ctx.save();
        ctx.translate(bit.x, bit.y);
        ctx.rotate(bit.turn);
        ctx.scale(1, Math.cos(bit.tilt));
        ctx.fillStyle = bit.colour;
        ctx.fillRect(-bit.long / 2, -bit.long / 4, bit.long, bit.long / 2);
        ctx.restore();
      }
      return bits.some((bit) => bit.y < h + 20);
    };
  },

  // Rockets that rise from below and burst into sparks that fall and fade, each a short
  // streak.
  fireworks(w, h) {
    type Spark = { x: number; y: number; vx: number; vy: number; life: number; colour: string };
    const rockets = Array.from({ length: Math.max(4, Math.round(w / 140)) }, (_, i) => ({
      at: i * 0.45 + rand(0, 0.3),
      x: rand(w * 0.12, w * 0.88),
      top: rand(h * 0.12, h * 0.45),
      hue: rand(0, 360),
      burst: false,
    }));
    const sparks: Spark[] = [];
    return (ctx, t, dt) => {
      ctx.lineCap = "round";
      for (const rocket of rockets) {
        if (rocket.burst || t < rocket.at) continue;
        const rise = (t - rocket.at) / 0.8;
        const y = h - (h - rocket.top) * Math.min(1, rise * (2 - rise));
        if (rise >= 1) {
          rocket.burst = true;
          for (let n = 0; n < 70; n++) {
            const angle = rand(0, Math.PI * 2);
            const speed = rand(40, 230);
            sparks.push({
              x: rocket.x,
              y,
              vx: Math.cos(angle) * speed,
              vy: Math.sin(angle) * speed,
              life: rand(1.1, 1.7),
              colour: `hsl(${rocket.hue + rand(-25, 25)} 95% 58%)`,
            });
          }
        } else {
          ctx.strokeStyle = `hsl(${rocket.hue} 90% 70%)`;
          ctx.lineWidth = 3;
          ctx.beginPath();
          ctx.moveTo(rocket.x, y + 14);
          ctx.lineTo(rocket.x, y);
          ctx.stroke();
        }
      }
      for (const spark of sparks) {
        if (spark.life <= 0) continue;
        spark.life -= dt;
        spark.vx *= 0.985;
        spark.vy = spark.vy * 0.985 + 110 * dt;
        spark.x += spark.vx * dt;
        spark.y += spark.vy * dt;
        ctx.save();
        ctx.globalAlpha *= Math.min(1, spark.life);
        ctx.strokeStyle = spark.colour;
        ctx.lineWidth = 2.4;
        ctx.beginPath();
        ctx.moveTo(spark.x - spark.vx * 0.06, spark.y - spark.vy * 0.06);
        ctx.lineTo(spark.x, spark.y);
        ctx.stroke();
        ctx.restore();
      }
      return rockets.some((rocket) => !rocket.burst) || sparks.some((spark) => spark.life > 0);
    };
  },

  // Flakes that drift down, swaying and turning, nearer ones larger and faster: six arms
  // in white over the same in a greyish blue, to be seen on white as on black.
  snow(w, h) {
    const flake = sprite(48, (ctx, size) => {
      const c = size / 2;
      const r = size * 0.42;
      const arms = (width: number, colour: string) => {
        ctx.strokeStyle = colour;
        ctx.lineWidth = width;
        ctx.lineCap = "round";
        ctx.beginPath();
        for (let n = 0; n < 6; n++) {
          const angle = (n * Math.PI) / 3;
          ctx.moveTo(c, c);
          ctx.lineTo(c + Math.cos(angle) * r, c + Math.sin(angle) * r);
          const bx = c + Math.cos(angle) * r * 0.55;
          const by = c + Math.sin(angle) * r * 0.55;
          for (const side of [-1, 1]) {
            const branch = angle + (side * Math.PI) / 4;
            ctx.moveTo(bx, by);
            ctx.lineTo(bx + Math.cos(branch) * r * 0.3, by + Math.sin(branch) * r * 0.3);
          }
        }
        ctx.stroke();
      };
      arms(size * 0.12, "rgba(90, 130, 185, 0.55)");
      arms(size * 0.05, "rgba(255, 255, 255, 0.98)");
    });
    const flakes = Array.from({ length: Math.round(Math.min(140, (w * h) / 4000)) }, () => {
      const near = rand(0.4, 1);
      return { x: rand(0, w), y: rand(-h, 0), size: 8 + near * 16, fall: 30 + near * 70, sway: rand(0, Math.PI * 2), turning: rand(-1, 1) };
    });
    return (ctx, t, dt) => {
      for (const one of flakes) {
        one.y += one.fall * dt;
        const x = one.x + Math.sin(t * 1.3 + one.sway) * 18;
        ctx.save();
        ctx.translate(x, one.y);
        ctx.rotate(one.sway + t * one.turning);
        ctx.drawImage(flake, -one.size / 2, -one.size / 2, one.size, one.size);
        ctx.restore();
      }
      return flakes.some((one) => one.y < h + 20);
    };
  },

  // Hearts that rise from the bottom, swaying, and fade as they near the top.
  hearts(w, h) {
    const kinds = ["💖", "💝", "❤️", "💕"].map(emoji);
    const hearts = Array.from({ length: Math.max(18, Math.round(w / 22)) }, () => ({
      x: rand(0, w),
      at: rand(0, 2.2),
      size: rand(22, 46),
      rise: rand(110, 210),
      sway: rand(0, Math.PI * 2),
      kind: pick(kinds),
    }));
    return (ctx, t) => {
      let going = false;
      for (const heart of hearts) {
        if (t < heart.at) {
          going = true;
          continue;
        }
        const y = h + heart.size - (t - heart.at) * heart.rise;
        if (y < -heart.size) continue;
        going = true;
        const x = heart.x + Math.sin((t - heart.at) * 2 + heart.sway) * 22;
        ctx.save();
        ctx.globalAlpha *= Math.min(1, Math.max(0, y / (h * 0.35)));
        ctx.drawImage(heart.kind, x - heart.size / 2, y - heart.size / 2, heart.size, heart.size);
        ctx.restore();
      }
      return going;
    };
  },

  // Balloons in bright colours that rise from below the conversation and out at the top,
  // each on its string.
  balloons(w, h) {
    const bodies = new Map(
      BRIGHT.map((colour) => [
        colour,
        sprite(96, (ctx, size) => {
          const r = size * 0.36;
          const cx = size / 2;
          const cy = size * 0.42;
          const shade = ctx.createRadialGradient(cx - r * 0.35, cy - r * 0.4, r * 0.1, cx, cy, r * 1.1);
          shade.addColorStop(0, "rgba(255, 255, 255, 0.85)");
          shade.addColorStop(0.25, colour);
          shade.addColorStop(1, colour);
          ctx.fillStyle = shade;
          ctx.beginPath();
          ctx.ellipse(cx, cy, r * 0.86, r, 0, 0, Math.PI * 2);
          ctx.fill();
          ctx.fillStyle = colour;
          ctx.beginPath();
          ctx.moveTo(cx, cy + r * 0.95);
          ctx.lineTo(cx - r * 0.14, cy + r * 1.18);
          ctx.lineTo(cx + r * 0.14, cy + r * 1.18);
          ctx.closePath();
          ctx.fill();
        }),
      ]),
    );
    const balloons = Array.from({ length: Math.max(8, Math.round(w / 55)) }, () => ({
      x: rand(w * 0.05, w * 0.95),
      at: rand(0, 2.5),
      size: rand(56, 92),
      rise: rand(80, 140),
      sway: rand(0, Math.PI * 2),
      body: bodies.get(pick(BRIGHT))!,
    }));
    return (ctx, t) => {
      let going = false;
      for (const balloon of balloons) {
        const y = h + balloon.size - Math.max(0, t - balloon.at) * balloon.rise;
        if (y < -balloon.size * 1.6) continue;
        going = true;
        if (t < balloon.at) continue;
        const lean = Math.sin((t - balloon.at) * 1.4 + balloon.sway);
        const x = balloon.x + lean * 14;
        const knot = y + balloon.size * 0.18;
        ctx.strokeStyle = "rgba(120, 120, 120, 0.8)";
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(x, knot);
        ctx.quadraticCurveTo(x - lean * 12, knot + balloon.size * 0.45, x + lean * 4, knot + balloon.size * 0.9);
        ctx.stroke();
        ctx.drawImage(balloon.body, x - balloon.size / 2, y - balloon.size * 0.42, balloon.size, balloon.size);
      }
      return going;
    };
  },

  // Soap bubbles that float up, wobbling, and each burst somewhere on the way.
  bubbles(w, h) {
    const bubble = sprite(96, (ctx, size) => {
      const c = size / 2;
      const r = size * 0.46;
      const skin = ctx.createRadialGradient(c, c, r * 0.6, c, c, r);
      skin.addColorStop(0, "rgba(180, 220, 255, 0.06)");
      skin.addColorStop(0.75, "rgba(150, 200, 255, 0.28)");
      skin.addColorStop(0.92, "rgba(255, 170, 230, 0.55)");
      skin.addColorStop(1, "rgba(120, 180, 255, 0.75)");
      ctx.fillStyle = skin;
      ctx.beginPath();
      ctx.arc(c, c, r, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = "rgba(255, 255, 255, 0.85)";
      ctx.beginPath();
      ctx.ellipse(c - r * 0.38, c - r * 0.42, r * 0.18, r * 0.1, -Math.PI / 4, 0, Math.PI * 2);
      ctx.fill();
    });
    const bubbles = Array.from({ length: Math.max(12, Math.round(w / 40)) }, () => ({
      x: rand(0, w),
      at: rand(0, 3),
      size: rand(26, 70),
      rise: rand(60, 120),
      sway: rand(0, Math.PI * 2),
      bursts: rand(h * 0.08, h * 0.7),
      burst: undefined as number | undefined,
    }));
    return (ctx, t) => {
      let going = false;
      for (const one of bubbles) {
        if (t < one.at) {
          going = true;
          continue;
        }
        const y = h + one.size - (t - one.at) * one.rise;
        const x = one.x + Math.sin((t - one.at) * 1.6 + one.sway) * 16;
        if (one.burst === undefined && y <= one.bursts) one.burst = t;
        if (one.burst === undefined) {
          going = true;
          const wobble = 1 + Math.sin(t * 6 + one.sway) * 0.04;
          ctx.drawImage(bubble, x - (one.size * wobble) / 2, y - one.size / 2, one.size * wobble, one.size);
          continue;
        }
        // Bursting: a ring that widens and fades, and a few drops flung out.
        const since = t - one.burst;
        if (since > 0.35) continue;
        going = true;
        const at = { x, y: one.bursts };
        ctx.save();
        ctx.globalAlpha *= 1 - since / 0.35;
        ctx.strokeStyle = "rgba(130, 180, 240, 0.9)";
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        ctx.arc(at.x, at.y, (one.size / 2) * (1 + since * 2), 0, Math.PI * 2);
        ctx.stroke();
        ctx.fillStyle = "rgba(130, 180, 240, 0.9)";
        for (let n = 0; n < 6; n++) {
          const angle = (n / 6) * Math.PI * 2 + one.sway;
          const reach = one.size / 2 + since * 140;
          ctx.beginPath();
          ctx.arc(at.x + Math.cos(angle) * reach, at.y + Math.sin(angle) * reach, 1.8, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.restore();
      }
      return going;
    };
  },
};
