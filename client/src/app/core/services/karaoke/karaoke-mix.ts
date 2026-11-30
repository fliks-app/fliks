import type { StemMode } from '../audio-player/stem-mix';
import { parseStored } from '../../utils/local-flag';

export const MODES: StemMode[] = ['instrumental', 'guide', 'original'];
/** Guide never reaches the ends: 0 is Instrumental and 1 is Original. */
export const GUIDE_MIN = 0.05;
export const MIX_KEY = 'fliks.karaoke.mix';

export interface SavedMix {
  mode: StemMode;
  guide: number;
}

export function readMix(): SavedMix | null {
  const m = parseStored(MIX_KEY) as Partial<SavedMix> | null;
  const ok = !!m && MODES.includes(m.mode as StemMode) && typeof m.guide === 'number' && m.guide >= GUIDE_MIN && m.guide <= 1 - GUIDE_MIN;
  return ok ? (m as SavedMix) : null;
}
