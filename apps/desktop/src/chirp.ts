// A short two-note chirp for agent alerts, made with Web Audio so Pigeon
// ships no sound file and never plays a path or URL it was given.
let context: AudioContext | undefined;

export function chirp() {
  try {
    const Ctx =
      window.AudioContext ??
      (window as unknown as { webkitAudioContext?: typeof AudioContext })
        .webkitAudioContext;
    if (!Ctx) return;
    context ??= new Ctx();
    const ctx = context;
    if (ctx.state === "suspended") void ctx.resume();
    const start = ctx.currentTime + 0.01;
    [880, 1320].forEach((frequency, i) => {
      const at = start + i * 0.11;
      const tone = ctx.createOscillator();
      const gain = ctx.createGain();
      tone.type = "sine";
      tone.frequency.value = frequency;
      gain.gain.setValueAtTime(0.0001, at);
      gain.gain.exponentialRampToValueAtTime(0.18, at + 0.015);
      gain.gain.exponentialRampToValueAtTime(0.0001, at + 0.1);
      tone.connect(gain).connect(ctx.destination);
      tone.start(at);
      tone.stop(at + 0.12);
    });
  } catch {
    // No audio device or the window may not play sound yet: stay silent.
  }
}
