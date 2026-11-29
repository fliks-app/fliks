export const CROSSFADE_MAX_S = 12;
export const CROSSFADE_STEPS = [0, 2, 4, 6, 8, 10, 12];
/** Seconds of preload kept on top of the longest fade. */
export const PRELOAD_MARGIN_S = 8;
/** Past this lag the fade would outlast the old track: the hand-over is a hard cut. */
const START_GRACE_S = 1.5;

/** Fade length for a track: the pref clamped to half the track so the two fades never overlap; 0 is a hard cut. */
export function fadeLength(pref: number, duration: number): number {
  if (!(pref > 0) || !(duration > 0)) return 0;
  return Math.min(pref, CROSSFADE_MAX_S, duration / 2);
}

/** True in the first moments of the last `n` seconds. */
export function fadeDue(n: number, duration: number, position: number): boolean {
  const left = duration - position;
  return n > 0 && left <= n && left > n - START_GRACE_S;
}

/** Equal-power factors at progress `p` (0 to 1). */
export function fadeFactors(p: number): { out: number; incoming: number } {
  const x = Math.min(1, Math.max(0, p)) * (Math.PI / 2);
  return { out: Math.cos(x), incoming: Math.sin(x) };
}
