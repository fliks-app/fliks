import { Injectable, inject, signal } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import type { PlaybackEngine, VariantTrack } from './playback-engine/playback-engine';
import { bucketResolutionLabel, type PlaybackMode } from '../utils/player.utils';
import { PlayerSettingsService } from './player-settings.service';
import { ServerConfigService } from './server-config.service';

export interface QualityOption {
  id: string;      // 'auto' | 'original' | '2160p' | '1080p' | 'eco-1080p' | ...
  label: string;   // "Auto", "1080p", "4K", ...
  height: number;  // 0 for auto, source height for original, profile height
  width?: number;  // target width (from the backend; avoids re-deriving from id)
  /** Total (video+audio) target bitrate in bps for this rung, from the
   *  backend — the authoritative per-rung bitrate for the stats overlay. */
  totalBitrateBps?: number;
  /** Low-consumption ("faible consommation") rung. */
  lowBandwidth?: boolean;
}

/** Persisted user choice for quality (same key across sessions). */
const PLAYER_QUALITY_STORAGE_KEY = 'player.qualityId';
/** Persisted for a pick of the top rung: the best quality of whichever title plays next. Never sent to the server. */
export const BEST_QUALITY_ID = 'best';

/** ABR: prefer starting at 720p+ and staying there; go below only when no variant meets the restriction. */
// Seed high so Shaka picks the top variant on the first segment; ABR recalibrates once real bandwidth is observed.
const ABR_DEFAULT_BANDWIDTH_ESTIMATE = 100_000_000;
/** Last measured bandwidth per server, seeding the next start instead of {@link ABR_DEFAULT_BANDWIDTH_ESTIMATE}. */
const BANDWIDTH_STORAGE_KEY = 'player.bandwidthEstimate';
/** When each server's estimate was last stored (epoch ms). */
const BANDWIDTH_AT_STORAGE_KEY = 'player.bandwidthEstimateAt';
/** Last speed-test attempt per server, so a failing run is not retried on every play. */
const BANDWIDTH_ATTEMPT_STORAGE_KEY = 'player.speedTestAttemptAt';

/** Find a variant track by profile name in its URL (e.g. '480p' matches '/480p/'), or null. */
export function findVariantByProfileName(tracks: VariantTrack[], profileName: string): VariantTrack | null {
  const path = `/${profileName}/`;
  return tracks.find((t) => t.originalVideoId?.includes(path)) ?? null;
}

/** Largest variant height ≤ targetHeight; the smallest if none fits. */
export function findBestVariantForHeight(tracks: VariantTrack[], targetHeight: number): VariantTrack {
  const below = tracks.filter((t) => (t.height ?? 0) <= targetHeight);
  if (below.length) {
    return below.reduce((a, b) => ((a.height ?? 0) >= (b.height ?? 0) ? a : b));
  }
  return tracks.reduce((a, b) => ((a.height ?? 0) <= (b.height ?? 0) ? a : b));
}

/** Id of the top rung excluding 'auto'; undefined for an empty or auto-only list. */
// The backend sorts by tier, not height: a scope source's `original` is shorter than its eco rung.
export function highestRungId(options: QualityOption[]): string | undefined {
  return options.find((q) => q.id !== 'auto')?.id;
}

@Injectable({ providedIn: 'root' })
export class QualityManagerService {
  private readonly translate = inject(TranslateService);
  private readonly playerSettings = inject(PlayerSettingsService);
  private readonly serverConfig = inject(ServerConfigService);
  readonly activeQualityId = signal('auto');
  readonly availableQualities = signal<QualityOption[]>([]);
  readonly activeResolution = signal('');

  /** Build the quality options from playback info: the backend's authoritative `qualities` list plus "Auto". */
  buildQualityOptions(playbackInfo: {
    playMethod: string;
    videoCopyStream: boolean;
    source: { width?: number; height?: number };
    qualities?: {
      id: string;
      label: string;
      height: number;
      width?: number;
      totalBitrateBps?: number;
      lowBandwidth?: boolean;
    }[];
  }): void {
    const prefs = this.playerSettings.get();
    const all: QualityOption[] = [
      { id: 'auto', label: this.translate.instant('player.auto'), height: 0 },
    ];
    for (const q of playbackInfo.qualities ?? []) {
      all.push({
        id: q.id,
        label: q.label,
        height: q.height,
        width: q.width,
        totalBitrateBps: q.totalBitrateBps,
        lowBandwidth: q.lowBandwidth,
      });
    }
    // Hide the eco rungs entirely when the player setting says so.
    const visible = prefs.showEcoQualities
      ? all
      : all.filter((q) => !q.lowBandwidth);
    this.availableQualities.set(visible);
  }

  /** Id of the highest rung offered (excluding 'auto'); pins a no-ABR engine (desktop mpv) to one variant. */
  topRungId(): string | undefined {
    return highestRungId(this.availableQualities());
  }

  /** Restore the persisted rung BEFORE negotiating playback; sent verbatim since the backend resolves rungs minted on another ladder; `best` is held back and resolved once the ladder is known. */
  restorePreference(): void {
    this.activeQualityId.set(this.readFromStorage() ?? 'auto');
  }

  /** Adopt the rung the backend reports for the negotiated session, so the selector names what is served;
   *  a restored `best` becomes this title's top rung (call after `buildQualityOptions`). */
  adoptNegotiatedQuality(id: string | undefined): void {
    const rung = this.activeQualityId() === BEST_QUALITY_ID ? this.topRungId() : undefined;
    const adopted = rung ?? id;
    if (adopted) this.activeQualityId.set(adopted);
  }

  /** Select a quality option: configure ABR or lock to a variant. `persist` false for internal restore/fallback calls so they don't overwrite the preference. */
  selectQuality(
    option: QualityOption,
    engine: PlaybackEngine | null,
    playbackMode: PlaybackMode,
    force = false,
    persist = false,
  ): void {
    if (!force && option.id === this.activeQualityId()) return;
    this.activeQualityId.set(option.id);
    if (persist) this.persistPreference(option);

    if (!engine) return;

    if (option.id === 'auto') {
      if (playbackMode !== 'direct') {
        // ABR for HLS: enable + trim buffer to 5s so ABR can switch quality quickly.
        // The server restarts FFmpeg at the new quality from the current segment.
        engine.configure?.({
          abr: {
            enabled: true,
            defaultBandwidthEstimate: this.startBandwidthEstimate(),
            // useNetworkInformation is conservative or unsupported; seed from our estimate and let Shaka measure real segments.
            useNetworkInformation: false,
            switchInterval: 5,              // Re-evaluate every 5s (default: 8)
            bandwidthUpgradeTarget: 0.7,    // Upgrade at 70% headroom (default: 0.85 = more conservative)
            bandwidthDowngradeTarget: 0.95, // Downgrade only when nearly saturated
            // Don't fetch a rung larger than the player element (DPR-aware):
            // a 4K rung on a 1080p view only wastes bandwidth and stalls slow links.
            restrictToElementSize: true,
            advanced: {
              // 5 MB observed before ABR decides: a slow FFmpeg first segment would otherwise read as saturation at the 128 KB default.
              minTotalBytes: 5_000_000,
              // Longer window (default ~9s) so a transcode-warmup outlier weighs less.
              slowHalfLife: 30,
            },
          },
          streaming: { bufferBehind: 5 },
        });
      } else {
        engine.configure?.({ abr: { enabled: true } });
      }
      return;
    }

    // Disable ABR and lock to a specific variant
    engine.configure?.({ abr: { enabled: false } });
    const allTracks = engine.getVariantTracks?.() ?? [];

    if (!allTracks.length) {
      // No variant tracks (native player): use profile maxWidth; must match backend PROFILES exactly (ExoPlayer off-by-one).
      const isOriginal = option.id === 'original';
      const w = isOriginal
        ? 99999
        : (option.width ?? Math.round((option.height * 16) / 9));
      const h = isOriginal ? 99999 : option.height;
      engine.selectVariantTrack?.({ height: h, width: w }, true);
      return;
    }

    // Preserve current audio track: filter variants to those matching the active audioId
    const activeTrack = allTracks.find((t) => t.active);
    const activeAudioId = activeTrack?.audioId;
    const tracks =
      activeAudioId != null
        ? allTracks.filter((t) => t.audioId === activeAudioId)
        : allTracks;
    const candidates = tracks.length ? tracks : allTracks;

    const wasPaused = engine.paused;

    const target = option.id === 'original'
      ? candidates.reduce((a, b) => ((a.height ?? 0) >= (b.height ?? 0) ? a : b))
      : findVariantByProfileName(candidates, option.id)
        ?? findBestVariantForHeight(candidates, option.height);

    // Skip when already on the target, one resolution exists or no active track yet: avoids clearBuffer cancelling init.mp4.
    if (target && activeTrack && target.id === activeTrack.id) return;
    // Deduplicate by video height — multi-audio creates N variants per resolution.
    const uniqueHeights = new Set(candidates.map((t) => t.height));
    if (uniqueHeights.size <= 1) return;

    engine.selectVariantTrack?.(target, true);

    // Restore pause state — clearBuffer can trigger autoplay
    if (wasPaused) engine.pause();
  }

  /** After buildQualityOptions + adoptNegotiatedQuality: re-apply the active rung to the engine with force=true. */
  applyQualityPreferenceAfterLoad(
    engine: PlaybackEngine | null,
    playbackMode: PlaybackMode,
  ): void {
    const option = this.availableQualities().find(q => q.id === this.activeQualityId())
      ?? this.availableQualities().find(q => q.id === 'auto')
      ?? this.availableQualities()[0];
    if (!option) return;
    this.selectQuality(option, engine, playbackMode, true);
  }

  /** Persist the chosen rung id, or `best` for the top rung. Re-sent on the next negotiation, where the
   *  backend maps it onto the ladder it serves. */
  persistPreference(option: QualityOption): void {
    const id = option.id !== 'auto' && option.id === this.topRungId() ? BEST_QUALITY_ID : option.id;
    try {
      localStorage.setItem(
        PLAYER_QUALITY_STORAGE_KEY,
        JSON.stringify({ id }),
      );
    } catch {
      /* private mode / quota */
    }
  }

  /** ABR seed for a start: what the player last measured on this server, else {@link ABR_DEFAULT_BANDWIDTH_ESTIMATE}. */
  startBandwidthEstimate(): number {
    try {
      const bps = (JSON.parse(localStorage.getItem(BANDWIDTH_STORAGE_KEY) ?? '{}') as Record<string, unknown>)[
        this.serverConfig.serverUrl()
      ];
      return typeof bps === 'number' && bps > 0 ? bps : ABR_DEFAULT_BANDWIDTH_ESTIMATE;
    } catch {
      return ABR_DEFAULT_BANDWIDTH_ESTIMATE;
    }
  }

  /** Store the engine's bandwidth estimate for this server; an unmeasured value is ignored. */
  rememberBandwidth(bps: number | null | undefined): void {
    if (!bps || !Number.isFinite(bps) || bps <= 0) return;
    this.writeServerEntry(BANDWIDTH_STORAGE_KEY, Math.round(bps));
  }

  /** Records a speed-test outcome: every run stamps the attempt, a successful one also the estimate. */
  markSpeedTest(succeeded: boolean): void {
    const now = Date.now();
    this.writeServerEntry(BANDWIDTH_ATTEMPT_STORAGE_KEY, now);
    if (succeeded) this.writeServerEntry(BANDWIDTH_AT_STORAGE_KEY, now);
  }

  /** When this server's estimate was last measured by a speed test, or null when none was. */
  bandwidthStoredAt(): number | null {
    return this.readServerEntry(BANDWIDTH_AT_STORAGE_KEY);
  }

  /** When a speed test last ended on this server, whatever its outcome. */
  speedTestAttemptedAt(): number | null {
    return this.readServerEntry(BANDWIDTH_ATTEMPT_STORAGE_KEY);
  }

  private readServerEntry(key: string): number | null {
    try {
      const v = (JSON.parse(localStorage.getItem(key) ?? '{}') as Record<string, unknown>)[this.serverConfig.serverUrl()];
      return typeof v === 'number' ? v : null;
    } catch {
      return null;
    }
  }

  private writeServerEntry(key: string, value: number): void {
    try {
      const all = JSON.parse(localStorage.getItem(key) ?? '{}') as Record<string, number>;
      all[this.serverConfig.serverUrl()] = value;
      localStorage.setItem(key, JSON.stringify(all));
    } catch {
      /* private mode / quota / corrupt entry */
    }
  }

  /** Resolution label of a file (source dimensions) via the bucketing helper (anamorphic/scope crops, e.g. 1918×872 → 1080p). */
  resolutionLabel(w?: number, h?: number): string {
    return bucketResolutionLabel(w, h) ?? (w && h ? `${w}x${h}` : '?');
  }

  /** The served rung (from playback-info) holding a variant: smallest width x height box that contains it, since a cropped source's variant is smaller than its rung. */
  rungForVariant(w?: number, h?: number): QualityOption | undefined {
    if (!w || !h) return undefined;
    return this.availableQualities()
      .filter((q) => q.id !== 'auto' && q.width && q.width >= w && q.height >= h)
      .sort((a, b) => a.width! * a.height - b.width! * b.height || +!!a.lowBandwidth - +!!b.lowBandwidth || +(a.id === 'original') - +(b.id === 'original'))[0];
  }

  /** Transcode rung name of a variant, the key of `transcodeBitrateByQuality`; null for a copy (`original`) or no match. */
  transcodeTierFromVariantHeight(h: number, w?: number): string | null {
    const rung = this.rungForVariant(w, h);
    return rung && rung.id !== 'original' ? rung.id : null;
  }

  // ── Private helpers ──

  private readFromStorage(): string | null {
    try {
      const raw = localStorage.getItem(PLAYER_QUALITY_STORAGE_KEY);
      if (!raw) return null;
      const parsed = JSON.parse(raw) as { id?: string };
      return typeof parsed.id === 'string' ? parsed.id : null;
    } catch {
      return null;
    }
  }
}
