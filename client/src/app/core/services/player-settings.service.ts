import { Injectable, inject, signal } from '@angular/core';
import { DeviceService } from './device.service';
import { normalizeLangCode, normalizeLangTag } from '../utils/language.utils';
import {
  DOM_SUBTITLE_HEIGHT_FRACTION,
  NATIVE_SUBTITLE_SIZE_SCALE,
  SUBTITLE_MIN_TEXT_PX,
} from '../utils/subtitle-presets';


/** How much the viewer wants a hearing-impaired (SDH) track: `avoid` unless nothing else carries the language,
 *  `prefer` asks for it, `any` takes the first track. */
export type HearingImpairedPreference = 'avoid' | 'any' | 'prefer';

export interface PlayerSettings {
  // Audio
  preferredAudioLanguage: string;
  /** `preferred`: the language above; `original`: the title's language; `default`: the file's default flag; `first`: first track.
   *  Every mode falls back to the first track when unsatisfiable. */
  audioSelectionMode: 'preferred' | 'original' | 'default' | 'first';
  rememberAudioSelections: boolean;
  // Video
  forceDisableHdr: boolean;
  /** Show the low-consumption ("faible consommation") quality rungs in the
   *  player quality menu. */
  showEcoQualities: boolean;
  // Subtitles
  preferredSubtitleLanguage: string;
  /** `off`: never; `onlyForced`: foreign-dialogue track only; `intelligent`: full track when audio is foreign, else forced;
   *  `always`: a full track whenever the language exists. */
  subtitleMode: 'off' | 'onlyForced' | 'intelligent' | 'always';
  subtitleHearingImpaired: HearingImpairedPreference;
  rememberSubtitleSelections: boolean;
  /** Show the file format (SRT, VTT, ASS…) in the subtitle pickers. Off by
   *  default: the language and the flags are what most viewers pick on. */
  showSubtitleFormat: boolean;
  // Subtitle appearance
  subtitleSize: string;
  subtitleColor: string;
  subtitleShadow: string;
  subtitleBackground: string;
  // Subtitle position
  subtitleBottomMargin: number;
  subtitleTopMargin: number;
  // Skip intro
  autoSkipIntro: boolean;
  // Play the next episode automatically when one finishes (series).
  autoPlayNext: boolean;
  /** Android and iOS: keep the sound going with the screen off or the app left. */
  backgroundAudio: boolean;
  /** Phones: open the player in landscape. */
  landscapeOnOpen: boolean;
  /** Time the link to the server before a play when the estimate is a week old (never on a metered network). */
  autoSpeedTest: boolean;
  /** Phones: keep the picture and controls out of the camera cutout. */
  avoidNotch: boolean;
}

/** Empty stays empty: it is the "no preference" value, not a language. */
function foldLang(code: string): string {
  return code ? normalizeLangCode(code) : '';
}

const SETTINGS_KEY = 'player.settings';
const AUDIO_SELECTIONS_KEY = 'player.audioSelections';
const SUB_SELECTIONS_KEY = 'player.subtitleSelections';

const DEFAULTS: PlayerSettings = {
  preferredAudioLanguage: '',
  audioSelectionMode: 'default',
  rememberAudioSelections: true,
  forceDisableHdr: false,
  showEcoQualities: true,
  preferredSubtitleLanguage: '',
  subtitleMode: 'intelligent',
  subtitleHearingImpaired: 'avoid',
  rememberSubtitleSelections: true,
  showSubtitleFormat: false,
  subtitleSize: 'normal',
  subtitleColor: 'white',
  subtitleShadow: 'drop',
  subtitleBackground: 'transparent',
  subtitleBottomMargin: 5,
  subtitleTopMargin: 5,
  autoSkipIntro: false,
  autoPlayNext: true,
  backgroundAudio: false,
  landscapeOnOpen: true,
  autoSpeedTest: true,
  avoidNotch: false,
};

/** The audio-stream fields the track selection reads. */
export interface AudioStreamChoice {
  language?: string;
  /** BCP-47 tag (`pt-PT`): the variant a remembered pick pins down. */
  languageTag?: string;
  isDefault?: boolean;
  commentary?: boolean;
  audioDescription?: boolean;
  channels?: number;
  codec?: string;
  /** Server-derived track markers (`commentary`, `original`, …). */
  trackMarkers?: readonly string[];
}

/** Markers of a track nobody wants by default: another track of the language is picked over it. */
const SIDE_TRACK_MARKERS = ['commentary', 'audioDescription', 'karaoke', 'musicAndEffects'];

function isSideTrack(s: AudioStreamChoice): boolean {
  return !!s.commentary || !!s.audioDescription || !!s.trackMarkers?.some((m) => SIDE_TRACK_MARKERS.includes(m));
}

function audioRole(s: AudioStreamChoice): 'main' | 'commentary' | 'ad' {
  if (s.commentary || s.trackMarkers?.includes('commentary')) return 'commentary';
  return s.audioDescription || s.trackMarkers?.includes('audioDescription') ? 'ad' : 'main';
}

/** The remembered form of a track, `language:role:channels[:variant]`: what carries
 *  across episodes whose track order differs. */
export function rememberedAudioKey(s: AudioStreamChoice): string {
  const tag = normalizeLangTag(s.languageTag);
  return `${normalizeLangCode(s.language)}:${audioRole(s)}:${s.channels ?? ''}${tag ? ':' + tag : ''}`;
}

/** A remembered subtitle pick, `language[:forced][:embedded][:image][:hi][:variant]` (`variant`
 *  is a tag like `pt-PT`, which no flag resembles), or `off`. */
export function rememberedSubtitleValue(
  language: string,
  flags: { forced?: boolean; embedded?: boolean; image?: boolean; hearingImpaired?: boolean },
  languageTag?: string | null,
): string {
  return [
    language,
    flags.forced && 'forced',
    flags.embedded && 'embedded',
    flags.image && 'image',
    flags.hearingImpaired && 'hi',
    normalizeLangTag(languageTag),
  ].filter(Boolean).join(':');
}

export function parseRememberedSubtitle(saved: string) {
  const parts = saved.split(':');
  return {
    language: normalizeLangCode(parts[0]),
    forced: parts.includes('forced'),
    embedded: parts.includes('embedded'),
    image: parts.includes('image'),
    hearingImpaired: parts.includes('hi'),
    variant: normalizeLangTag(parts.slice(1).find((p) => /[-_]/.test(p))),
  };
}

/** Stream a remembered key names: same language (variant if some stream has it), then role, then channel count;
 *  bare `language` and `language:ordinal` keys match too. */
export function matchRememberedAudio(
  saved: string,
  streams: AudioStreamChoice[],
): number | undefined {
  const [lang, second, channels, variant] = saved.split(':');
  const inLang = streams
    .map((s, i) => (normalizeLangCode(s.language) === normalizeLangCode(lang) ? i : -1))
    .filter((i) => i >= 0);
  if (!inLang.length) return undefined;
  const sameVariant = variant ? inLang.filter((i) => normalizeLangTag(streams[i].languageTag) === normalizeLangTag(variant)) : [];
  const same = sameVariant.length ? sameVariant : inLang;
  if (second === undefined || /^\d+$/.test(second)) {
    return same[Number(second ?? 0)] ?? same[0];
  }
  const sameRole = same.filter((i) => audioRole(streams[i]) === second);
  const pool = sameRole.length ? sameRole : same;
  return pool.find((i) => String(streams[i].channels ?? '') === channels) ?? pool[0];
}

/** Stream the language targets: a main track over a side one (unless nothing else carries the
 *  language), a track the device decodes (`playableCodecs`) over one it does not, as long as it keeps
 *  the channels of the default track up to `maxChannels`, then the `original`-flagged one when
 *  `preferOriginal`, then the default-flagged one. */
export function pickAudioStreamForLanguage(
  streams: AudioStreamChoice[],
  language: string,
  preferOriginal = false,
  playableCodecs?: readonly string[],
  maxChannels?: number,
): number | undefined {
  const want = normalizeLangCode(language);
  const same = streams
    .map((s, i) => (normalizeLangCode(s.language) === want ? i : -1))
    .filter((i) => i >= 0);
  const main = same.filter((i) => !isSideTrack(streams[i]));
  const sided = main.length ? main : same;
  const defaultChannels = (streams[sided.find((i) => streams[i].isDefault) ?? sided[0]]?.channels) ?? 0;
  const minChannels = Math.min(defaultChannels, maxChannels ?? defaultChannels);
  const playable = playableCodecs
    ? sided.filter(
        (i) =>
          playableCodecs.includes((streams[i].codec ?? '').toLowerCase()) &&
          (streams[i].channels ?? 0) >= minChannels,
      )
    : [];
  const pool = playable.length ? playable : sided;
  const original = preferOriginal ? pool.find((i) => streams[i].trackMarkers?.includes('original')) : undefined;
  return original ?? pool.find((i) => streams[i].isDefault) ?? pool[0];
}

// ── Subtitle appearance maps ──

/** DOM cue sizes use the native ladder in `vmin` (a rotation doesn't resize them; `vh` collapsed to ~12px in landscape), under the native renderers' floor. */
export function domCueFontSize(scale: number): string {
  const size = `${+(scale * DOM_SUBTITLE_HEIGHT_FRACTION * 100).toFixed(2)}vmin`;
  // Chromium below 79 (Tizen 6.0) drops `max()`; a TV is well above the floor.
  if (globalThis.CSS?.supports?.('width', 'max(1px, 1px)') === false) return size;
  return `max(${+(scale * SUBTITLE_MIN_TEXT_PX).toFixed(2)}px, ${size})`;
}

export const SUBTITLE_SIZE_MAP: Record<string, string> = Object.fromEntries(
  Object.entries(NATIVE_SUBTITLE_SIZE_SCALE).map(([size, scale]) => [
    size,
    domCueFontSize(scale),
  ]),
);

export const SUBTITLE_COLOR_MAP: Record<string, string> = {
  white: '#ffffff', yellow: '#ffff00', green: '#00ff00', cyan: '#00ffff',
};

export const SUBTITLE_SHADOW_MAP: Record<string, string> = {
  none: 'none',
  drop: '0 2px 4px rgba(0,0,0,0.9)',
  outline: '-1px -1px 0 #000, 1px -1px 0 #000, -1px 1px 0 #000, 1px 1px 0 #000',
  raised: '0 0 4px rgba(0,0,0,0.9), 0 0 8px rgba(0,0,0,0.7), 1px 1px 2px rgba(0,0,0,0.8)',
};

export const SUBTITLE_BG_MAP: Record<string, string> = {
  transparent: 'transparent',
  semi: 'rgba(0,0,0,0.5)',
  black: 'rgba(0,0,0,0.9)',
};

@Injectable({ providedIn: 'root' })
export class PlayerSettingsService {
  private readonly device = inject(DeviceService);
  readonly settings = signal<PlayerSettings>(this.load());

  private load(): PlayerSettings {
    // 10-foot UI: default to large subtitles on every TV form factor
    // (AndroidTV / Tizen / webOS — still overridable by the user).
    const defaults: PlayerSettings = this.device.isTv()
      ? { ...DEFAULTS, subtitleSize: 'xlarge' }
      : { ...DEFAULTS };
    try {
      const raw = localStorage.getItem(SETTINGS_KEY);
      if (raw) {
        const stored = JSON.parse(raw);
        if (!stored.audioSelectionMode) {
          stored.audioSelectionMode = stored.useDefaultAudioStream ? 'default' : 'preferred';
        }
        delete stored.useDefaultAudioStream;
        const merged = { ...defaults, ...stored };
        // Older builds stored ISO 639-2 ("fra"), which matches no track: every
        // list is canonicalised to ISO 639-1 now.
        merged.preferredAudioLanguage = foldLang(merged.preferredAudioLanguage);
        merged.preferredSubtitleLanguage = foldLang(merged.preferredSubtitleLanguage);
        return merged;
      }
    } catch { /* ignore */ }
    return defaults;
  }

  save(settings: PlayerSettings) {
    this.settings.set(settings);
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
  }

  /** Save a single field (or a few) without rebuilding the whole object —
   *  used by the in-player panels that change one setting per tap. */
  patch(partial: Partial<PlayerSettings>) {
    this.save({ ...this.settings(), ...partial });
  }

  get(): PlayerSettings {
    return this.settings();
  }

  /** The language audio auto-selection targets; undefined in `default` / `first` modes.
   *  @param originalLanguage The title's original language (TMDB, ISO 639-1). */
  audioLanguage(originalLanguage?: string | null): string | undefined {
    const s = this.get();
    if (s.audioSelectionMode === 'original') {
      return originalLanguage ? normalizeLangCode(originalLanguage) : undefined;
    }
    if (s.audioSelectionMode === 'preferred') {
      return s.preferredAudioLanguage || undefined;
    }
    return undefined;
  }

  /** Resolves the preferred audio stream index for a media file, shared by the local player and Cast. */
  resolveAudioStreamIndex(
    mediaFileId: number,
    audioStreams: AudioStreamChoice[],
    mediaId?: number,
    originalLanguage?: string | null,
    picked?: number,
    playableCodecs?: readonly string[],
    maxChannels?: number,
  ): number | undefined {
    if (!audioStreams.length) return undefined;
    const s = this.get();

    // Priority 0: a track the viewer picked for this launch.
    if (picked != null && audioStreams[picked]) return picked;

    // Priority 1: remembered selection always wins, whatever the mode.
    // Uses mediaId (series/movie) so the choice carries across episodes.
    if (s.rememberAudioSelections && mediaId) {
      const saved = this.getRememberedAudioTrack(mediaId);
      const idx = saved ? matchRememberedAudio(saved, audioStreams) : undefined;
      if (idx != null) return idx;
    }

    // Priority 2: the mode's target language.
    const lang = this.audioLanguage(originalLanguage);
    if (lang) {
      const idx = pickAudioStreamForLanguage(audioStreams, lang, s.audioSelectionMode === 'original', playableCodecs, maxChannels);
      if (idx != null) return idx;
    }

    // Resolved here, not left to the container: the HLS paths rebuild the audio group and always mark the first rendition default.
    if (s.audioSelectionMode === 'default') {
      const idx = audioStreams.findIndex((a) => a.isDefault);
      if (idx >= 0) return idx;
    }

    // Priority 4: the first track, and the fallback for every unmet mode.
    return 0;
  }

  // ── Audio track memory ──

  getRememberedAudioTrack(mediaFileId: number): string | null {
    return this.getFromMap(AUDIO_SELECTIONS_KEY, mediaFileId);
  }

  saveRememberedAudioTrack(mediaFileId: number, trackId: string) {
    this.saveToMap(AUDIO_SELECTIONS_KEY, mediaFileId, trackId);
  }

  // ── Subtitle track memory ──

  getRememberedSubtitleTrack(mediaFileId: number): string | null {
    return this.getFromMap(SUB_SELECTIONS_KEY, mediaFileId);
  }

  saveRememberedSubtitleTrack(mediaFileId: number, trackId: string | null) {
    if (trackId == null) {
      this.removeFromMap(SUB_SELECTIONS_KEY, mediaFileId);
    } else {
      this.saveToMap(SUB_SELECTIONS_KEY, mediaFileId, trackId);
    }
  }

  clearRememberedAudioTracks() {
    localStorage.removeItem(AUDIO_SELECTIONS_KEY);
  }

  clearRememberedSubtitleTracks() {
    localStorage.removeItem(SUB_SELECTIONS_KEY);
  }

  // ── Helpers ──

  private getFromMap(key: string, id: number): string | null {
    try {
      const raw = localStorage.getItem(key);
      if (raw) {
        const map: Record<string, string> = JSON.parse(raw);
        return map[String(id)] ?? null;
      }
    } catch { /* ignore */ }
    return null;
  }

  private saveToMap(key: string, id: number, value: string) {
    try {
      const raw = localStorage.getItem(key);
      const map: Record<string, string> = raw ? JSON.parse(raw) : {};
      map[String(id)] = value;
      localStorage.setItem(key, JSON.stringify(map));
    } catch { /* ignore */ }
  }

  private removeFromMap(key: string, id: number) {
    try {
      const raw = localStorage.getItem(key);
      if (raw) {
        const map: Record<string, string> = JSON.parse(raw);
        delete map[String(id)];
        localStorage.setItem(key, JSON.stringify(map));
      }
    } catch { /* ignore */ }
  }
}
