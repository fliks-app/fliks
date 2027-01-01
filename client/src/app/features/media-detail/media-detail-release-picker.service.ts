import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { TranslateService } from '@ngx-translate/core';
import { filter, firstValueFrom, timeout } from 'rxjs';
import { SseService } from '../../core/services/sse.service';
import { releaseSearchContext } from './release-search-stream.service';
import { ToastService } from '../../core/services/toast.service';
import { PluginUiRegistryService } from '../../core/plugin-ui/plugin-ui-registry.service';
import { formatRelativeTime } from '../../core/utils/relative-time';
import type { ReleasePickerPair } from '@fliks/plugin-ui';
import type { AcquisitionProvider } from '../../core/plugin-ui/plugin-ui-response';
import type { AcquisitionTarget } from '../../core/acquisition/acquisition';

/** The picker's verdict on a release, and for a passed-over one the criterion that lost it. */
export type ReleaseLabel = 'best' | 'passed_over' | 'rejected' | 'blocked';
export type LostOn = 'seeders' | 'rank' | 'score' | 'revision' | 'retail' | 'freeleech' | 'swarm' | 'size' | 'language' | 'full_season';

export interface MovieRelease {
  title: string;
  downloadUrl: string;
  /** The tracker's own page for this release, when the feed named one. Distinct from
   *  `downloadUrl`, which is the indexer's API endpoint and carries its key. */
  infoUrl?: string;
  qualityId: number;
  qualityName: string;
  rank: number;
  allowed: boolean;
  customFormatScore: number;
  blocklisted: boolean;
  /** The provider that found it; a grab goes back to it. */
  pluginId?: string;
  sourceId: number | string;
  sourceName: string;
  languages: { id: number; name: string }[];
  languageAllowed: boolean;
  size: number;
  /** Null for a provider with no swarm (a direct download). */
  seeders: number | null;
  leechers: number | null;
  rejections: { code: string; params?: Record<string, number | string> }[];
  freeleech: boolean;
  downloadVolumeFactor: number;
  isFullSeason: boolean;
  sizeDeviation: number | null;
  videoCodec: 'AV1' | 'HEVC' | 'VP9' | 'x264' | null;
  label?: ReleaseLabel;
  lostOn?: LostOn;
}

export interface GrabBody {
  downloadUrl?: string;
  sourceTitle?: string;
  sourceId?: number | string;
  /** Manual override for a release the profile would otherwise reject — never sent for an allowed grab. */
  force?: boolean;
  /** Echoed back from the search hit: the plugin cannot recover it from `downloadUrl`. */
  infoUrl?: string;
}

/** A search across providers can take minutes behind a busy lane. */
const GRAB_BEST_WAIT_MS = 10 * 60_000;

/** Substitutes `:id`/`:groupId`/`:itemId` and prefixes the plugin's proxy path.
 *  Null (never a request) when a placeholder the target doesn't cover survives. */
export function resolveReleasePickerUrl(pluginId: string, route: string, t: AcquisitionTarget): string | null {
  let path = route.replace(':id', String(t.mediaId));
  if (t.groupId != null) path = path.replace(':groupId', String(t.groupId));
  if (t.itemId != null) path = path.replace(':itemId', String(t.itemId));
  return /:[A-Za-z]/.test(path) ? null : `/api/plugins/${pluginId}${path}`;
}

/** Calls the `search`/`grab` routes of an acquisition provider, declared by its `ui.releasePicker` and reached through its proxy. */
@Injectable({ providedIn: 'root' })
export class MediaDetailReleasePickerService {
  private readonly http = inject(HttpClient);
  private readonly registry = inject(PluginUiRegistryService);
  private readonly sse = inject(SseService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  /** Providers able to search this target, in the admin order. */
  providersFor(target: Pick<AcquisitionTarget, 'kind' | 'level'>): AcquisitionProvider[] {
    return this.registry.providersFor(target.kind, target.level);
  }

  /** `searchId` names the waiting modal, echoed on every partial result so a modal ignores other searches; omitted means answer only, nothing streamed. */
  async search(pluginId: string, target: AcquisitionTarget, q?: string, searchId?: string): Promise<MovieRelease[]> {
    const url = this.resolve(pluginId, target, 'search');
    const params: Record<string, string> = { family: target.family };
    if (target.language) params['language'] = target.language;
    if (q?.trim()) params['q'] = q.trim();
    if (searchId) params['sid'] = searchId;
    return firstValueFrom(this.http.get<MovieRelease[]>(url, { params, context: releaseSearchContext() }));
  }

  async grab(pluginId: string, target: AcquisitionTarget, body: GrabBody = {}): Promise<void> {
    const url = this.resolve(pluginId, target, 'grab');
    return firstValueFrom(this.http.post<void>(url, { family: target.family, language: target.language ?? null, ...body }));
  }

  /** The core's search across every provider and grab of the best release (`POST /api/media/:id/grab-best`): the
   *  server answers 202 and reports the outcome as an SSE event, awaited here; anything but a grab is toasted and thrown.
   *  `replace` is the queue row the grab is made in place of; `pick` grabs that release instead of searching. */
  async grabBest(target: AcquisitionTarget, replace?: number, pick?: { pluginId: string; release: MovieRelease }): Promise<void> {
    const { groupId, itemId, family, language } = target;
    const payloadOf = (e: Record<string, unknown>) => (e['payload'] ?? {}) as Record<string, unknown>;
    const mine = (e: Record<string, unknown>): boolean => {
      const s = (payloadOf(e)['scope'] ?? {}) as Record<string, unknown>;
      return s['mediaId'] === target.mediaId && s['family'] === family && (s['groupId'] ?? null) === (groupId ?? null) && (s['itemId'] ?? null) === (itemId ?? null);
    };
    // Subscribed before the request: the outcome can land before the 202 does.
    const outcome = firstValueFrom(
      this.sse.grabBestEvents.pipe(filter(mine), timeout(GRAB_BEST_WAIT_MS)),
    ).catch(() => null);
    const r = pick?.release;
    const body = {
      groupId,
      itemId,
      family,
      language: language ?? null,
      ...(replace != null ? { replaceQueueId: replace } : {}),
      ...(pick && r
        ? { pluginId: pick.pluginId, release: { downloadUrl: r.downloadUrl, title: r.title, sourceId: r.sourceId, infoUrl: r.infoUrl ?? null, force: !r.allowed } }
        : {}),
    };
    await firstValueFrom(this.http.post<unknown>(`/api/media/${target.mediaId}/grab-best`, body));
    const found = await outcome;
    const result = (found && (payloadOf(found)['outcome'] as string | undefined)) || 'timeout';
    if (result === 'grabbed') {
      this.toast.success(this.translate.instant('media_detail.grab_best_grabbed'));
      return;
    }
    // Grabbed, and the transfer it was to replace stays.
    if (result === 'kept') {
      this.toast.warning(this.translate.instant('media_detail.grab_best_kept'));
      return;
    }
    const readyAt = result === 'busy' ? String(payloadOf(found!)['detail'] ?? '') : '';
    if (Date.parse(readyAt) - Date.now() >= 60_000) {
      const when = formatRelativeTime(readyAt, this.translate.currentLang() || 'en');
      this.toast.error(this.translate.instant('media_detail.grab_best_unavailable', { when }));
    } else {
      this.toast.error(this.translate.instant(`media_detail.grab_best_${result}`));
    }
    throw new Error(`grab-best: ${result}`);
  }

  /** Throws rather than firing a malformed request: every caller picked the provider from `providersFor`. */
  private resolve(pluginId: string, target: AcquisitionTarget, which: keyof ReleasePickerPair): string {
    const pair = this.providersFor(target).find((p) => p.pluginId === pluginId)?.routes.byKind[target.kind]?.[target.level];
    const url = pair && resolveReleasePickerUrl(pluginId, pair[which], target);
    if (!url) throw new Error('release picker route unavailable');
    return url;
  }
}
