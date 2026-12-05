// The sound of being called: a chime of four notes rising (E, G sharp, B and the E above,
// as bells: struck, then dying away), twice, then a pause; three seconds a turn, over and
// over. Made on the spot (no file to carry or to license), and the very same on iOS
// (`ringtoneTurn`, ios/Shared/RingSound.swift), number for number: change one, change both
// (and the notes the browser test listens for, RINGTONE_NOTES in e2e/chat.spec.ts). It was 440 and
// 480 Hz together in a phone's cadence until 2026-11-23, which is what a caller hears
// while the other side rings, not the sound of being rung. A browser lets a page make no
// sound before the page was touched: then there is none, and what is on screen has to do.
// (Android plays the device's own ringtone.)

/** A turn of the ringtone, in seconds; it starts again at once. */
const TURN = 3.0;
/** Where each of the two figures of a turn begins. */
const FIGURES = [0, 0.8];
/** From one note of a figure to the next. */
const STEP = 0.13;
/** The notes of a figure, as semitones above A (440 Hz): E5, G♯5, B5, E6. */
const NOTES = [7, 11, 14, 19];
/** What a note is made of: multiples of its pitch, how strong, and in how many seconds
 * each dies away to a third (the higher, the sooner: bright when struck, pure after). */
const PARTIALS: [multiple: number, strength: number, decay: number][] = [
  [1, 1.0, 0.35],
  [2, 0.35, 0.15],
  [3, 0.12, 0.08],
];
// A note comes in over 6 ms, and sounds for 1.4 s at most, fading over its last 0.2 s.
const ATTACK = 0.006;
const LIFE = 1.4;
const FADE = 0.2;
/** How loud: at most a quarter of full scale, where the notes overlap. */
const GAIN = 0.12;

/** One turn of the ringtone, as samples at `rate` per second. */
export function ringtoneTurn(rate: number): Float32Array<ArrayBuffer> {
  const samples = new Float32Array(Math.round(TURN * rate));
  for (const start of FIGURES) {
    NOTES.forEach((semitones, index) => {
      const pitch = 440 * 2 ** (semitones / 12);
      const from = Math.ceil((start + index * STEP) * rate);
      for (let at = from; at < samples.length; at++) {
        const time = at / rate - (start + index * STEP);
        if (time >= LIFE) break;
        const shape = Math.min(1, time / ATTACK, (LIFE - time) / FADE);
        let sound = 0;
        for (const [multiple, strength, decay] of PARTIALS) {
          sound += strength * Math.exp(-time / decay) * Math.sin(2 * Math.PI * multiple * pitch * time);
        }
        samples[at] = samples[at]! + GAIN * shape * sound;
      }
    });
  }
  return samples;
}

/** The turns made so far, by the rate they were made for. */
const made = new Map<number, Float32Array<ArrayBuffer>>();

/** Rings until what comes back is called. */
export function ring(): () => void {
  let context: AudioContext;
  try {
    context = new AudioContext();
  } catch {
    return () => {};
  }
  // (Made once for each rate: some 50 ms of work on a desktop, after the ring is on screen.)
  let samples = made.get(context.sampleRate);
  if (!samples) made.set(context.sampleRate, (samples = ringtoneTurn(context.sampleRate)));
  const turn = context.createBuffer(1, samples.length, context.sampleRate);
  turn.copyToChannel(samples, 0);
  const sound = context.createBufferSource();
  sound.buffer = turn;
  sound.loop = true;
  sound.connect(context.destination);
  sound.start();
  void context.resume().catch(() => {});
  return () => {
    sound.stop();
    void context.close().catch(() => {});
  };
}
