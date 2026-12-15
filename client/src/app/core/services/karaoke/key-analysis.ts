import type { KaraokeKey } from '../api/karaoke.models';

/** Under this correlation the key is a guess, not an estimate. */
export const SURE_KEY = 0.5;
export const SURE_TEMPO = 0.5;

const pc = (n: number) => ((n % 12) + 12) % 12;

/** `names` are the twelve tonics of the key's mode, from C. */
export function keyName(k: KaraokeKey, shift: number, names: { major: string[]; minor: string[] }): string {
  return names[k.mode][pc(k.tonic + shift)] ?? '';
}

/** `octaveOffset` is -1 where middle C is Do3 (solfège names) and 0 for scientific pitch (C4). */
export function noteName(midi: number, names: string[], octaveOffset = 0): string {
  const m = Math.round(midi);
  return `${names[pc(m)] ?? ''}${Math.floor(m / 12) - 1 + octaveOffset}`;
}
