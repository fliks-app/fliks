import { TvPlatform } from './device.service';

/** One kind per distinct behavioural trait-row (see `EngineTraits`).
 *  Adding a platform: a new member, one `ENGINE_TRAITS` row and one `engineKindFor` branch. */
export enum EngineKind {
  WEB = 'web',
  ANDROID = 'android',
  IOS = 'ios',
  DESKTOP = 'desktop',
  ANDROID_TV = 'androidtv',
  TIZEN = 'tizen',
  WEBOS = 'webos',
  CAST = 'cast',
}

/** Engine flags on `DeviceProfile`, optional because an absent key must stay distinct from `false` on the wire (absent `supportsDirectPlay` reads as `true`). */
export interface EngineTraits {
  /** Force MPEG-TS HLS only for single-audio sources (Tizen AVPlay). */
  useTsOnSingleAudio?: boolean;
  /** Engine consumes HLS `SUBTITLES` renditions natively. */
  supportsHlsSubtitles?: boolean;
  /** Engine surfaces one audio track per LANGUAGE rather than one per
   *  rendition, so same-language renditions can't be picked client-side. */
  dedupesAudioByLanguage?: boolean;
  /** Engine (AVKit) names the single audio muxed into the variants from a
   *  URI-less `EXT-X-MEDIA`; Shaka throws on one, so every other row leaves it off. */
  supportsMuxedAudioRendition?: boolean;
  /** Engine accelerates HLS from an `EXT-X-I-FRAME-STREAM-INF` rendition
   *  (Tizen AVPlay `setSpeed`). */
  supportsIFrameTrickPlay?: boolean;
  /** Engine renders bitmap (PGS/VOBSUB) subtitles from the container, so only DirectPlay carries them; otherwise burned in server-side. */
  supportsImageSubtitles?: boolean;
  /** Engine draws a bitmap subtitle loaded as a file of its own (mpv `sub-add`), not only from the container. Client-only. */
  sideloadsImageSubtitles?: boolean;
  /** Engine draws a styled ASS/SSA track with its original styling (libass); otherwise it is burned in server-side. Client-only. */
  rendersStyledSubtitles?: boolean;
  /** Engine reads text subtitles from the container in DirectPlay (libass/mpv), so no sidecar copy. Client-only. */
  readsContainerSubtitles?: boolean;
  /** Engine can attach a text subtitle to a raw DirectPlay file; else it needs an HLS `SUBTITLES` rendition. Client-only (absent on CAST). */
  sideloadsDirectPlaySubtitles?: boolean;
  /** Engine fetches seg-0 on a load-then-seek (web/Shaka + Cast receiver). */
  probesSegZero?: boolean;
  /** Engine can play a raw progressive file as DirectPlay. */
  supportsDirectPlay?: boolean;
  /** Engine switches audio tracks in place; `false` reloads with the pick as the DEFAULT rendition. Unset = true. */
  switchesAudioInPlace?: boolean;
  /** Client-side ABR (variant switching mid-playback). Client-only, so a plain required boolean. */
  supportsAbr: boolean;
}

/** Single source of truth for engine traits, one row per `EngineKind`. TV rows are only reached with `isNative === true`:
 *  the UA markers that set their `tvPlatform` also match the `isNative` regex. Vega loads the server's client and plays as WEB. */
export const ENGINE_TRAITS: Record<EngineKind, EngineTraits> = {
  [EngineKind.WEB]: {
    useTsOnSingleAudio: false,
    supportsHlsSubtitles: true,
    rendersStyledSubtitles: false,
    supportsImageSubtitles: false,
    sideloadsDirectPlaySubtitles: true,
    probesSegZero: true,
    supportsDirectPlay: true,
    supportsAbr: true,
  },
  [EngineKind.ANDROID]: {
    useTsOnSingleAudio: false,
    supportsHlsSubtitles: true,
    rendersStyledSubtitles: false,
    supportsImageSubtitles: true,
    sideloadsDirectPlaySubtitles: true,
    probesSegZero: false,
    supportsDirectPlay: true,
    supportsAbr: true,
  },
  // AVPlayer has no bitmap subtitle output and takes no sideloaded subtitle for
  // a progressive item: both need the HLS master (burn-in, SUBTITLES renditions).
  [EngineKind.IOS]: {
    useTsOnSingleAudio: false,
    supportsHlsSubtitles: true,
    supportsMuxedAudioRendition: true,
    rendersStyledSubtitles: false,
    supportsImageSubtitles: false,
    sideloadsDirectPlaySubtitles: false,
    probesSegZero: false,
    supportsDirectPlay: true,
    supportsAbr: true,
  },
  // mpv's ffmpeg HLS demuxer fetches seg-0 on load then seeks, so it needs the seg-0 early-start companion.
  // Sidecar subtitles (`sub-add`): mpv re-reads an HLS rendition segment on every seek, stacking cues. No ABR: one variant at open, so a single rung via `startQuality`.
  [EngineKind.DESKTOP]: {
    useTsOnSingleAudio: false,
    supportsHlsSubtitles: false,
    rendersStyledSubtitles: true,
    readsContainerSubtitles: true,
    supportsImageSubtitles: true,
    sideloadsImageSubtitles: true,
    sideloadsDirectPlaySubtitles: true,
    probesSegZero: true,
    supportsDirectPlay: true,
    supportsAbr: false,
  },
  [EngineKind.ANDROID_TV]: {
    useTsOnSingleAudio: false,
    supportsHlsSubtitles: true,
    rendersStyledSubtitles: false,
    supportsImageSubtitles: true,
    sideloadsDirectPlaySubtitles: true,
    probesSegZero: false,
    supportsDirectPlay: true,
    supportsAbr: true,
  },
  // AVPlay `open()` takes any remote URI, not just a manifest, and demuxes
  // MKV natively, so a compatible source Direct Plays without a remux.
  [EngineKind.TIZEN]: {
    useTsOnSingleAudio: true,
    supportsHlsSubtitles: false,
    supportsIFrameTrickPlay: true,
    rendersStyledSubtitles: false,
    supportsImageSubtitles: false,
    sideloadsDirectPlaySubtitles: true,
    probesSegZero: false,
    // AVPlay refuses every seek on a progressive HTTP file (seekTo, jumpForward, the IDLE seed): a remux keeps the quality and seeks.
    supportsDirectPlay: false,
    supportsAbr: true,
  },
  // webOS folds the audio group by language (eng/eng/hin gives two entries): a second English rendition is unreachable, only a reload swaps it.
  [EngineKind.WEBOS]: {
    useTsOnSingleAudio: false,
    supportsHlsSubtitles: false,
    dedupesAudioByLanguage: true,
    rendersStyledSubtitles: false,
    supportsImageSubtitles: false,
    sideloadsDirectPlaySubtitles: true,
    probesSegZero: false,
    supportsDirectPlay: true,
    // AudioTrack.enabled = true changes nothing and false on the playing track mutes it (LG C2, webOS TV 26).
    switchesAudioInPlace: false,
    supportsAbr: true,
  },
  [EngineKind.CAST]: {
    probesSegZero: true,
    supportsAbr: true,
  },
};

/** Resolve the engine kind from `tvPlatform` and `isNative`; a null `tvPlatform` splits DESKTOP/IOS/ANDROID/WEB (what `probesSegZero` keys on). CAST is never resolved here. */
export function engineKindFor(
  tvPlatform: TvPlatform,
  isNative: boolean,
  isDesktop = false,
  isIos = false,
): EngineKind {
  switch (tvPlatform) {
    case 'tizen':
      return EngineKind.TIZEN;
    case 'webos':
      return EngineKind.WEBOS;
    case 'androidtv':
      return EngineKind.ANDROID_TV;
    default:
      // Desktop is also `isNative` (the Electron UA matches), so it must be
      // checked first.
      if (isDesktop) return EngineKind.DESKTOP;
      if (!isNative) return EngineKind.WEB;
      return isIos ? EngineKind.IOS : EngineKind.ANDROID;
  }
}
