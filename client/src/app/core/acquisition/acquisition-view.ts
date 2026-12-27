import { Injectable, inject } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { icons } from '../../shared/icons';
import {
  describeAcquisition,
  HIDDEN_ACQUISITION_VIEW,
  unitWant,
  type AcquisitionAction,
  type AcquisitionActionId,
  type AcquisitionInput,
  type AcquisitionText,
  type AcquisitionView,
} from '../../shared/utils/acquisition-status';
import { collectScopedLeaves } from '../../shared/utils/download-format';
import type { MediaType } from '../enums/media-type.enum';
import type { Media } from '../services/api/media.service';
import { kindOf } from '../media-kinds';
import { translatePlural } from '../pipes/translate-plural.pipe';
import { AuthService } from '../services/auth.service';
import { SERVER_SINCE, ServerVersionService } from '../services/server-version.service';
import { DownloadProgressService, type DownloadLeaf, type MediaDownloadProgress } from '../services/download-progress.service';
import { TvService } from '../services/tv.service';
import { WantsStore, acquirable, type AcquisitionBase } from './acquisition';
import { AcquisitionFormatService } from './acquisition-format';
import type { AcquisitionActionContext } from './acquisition-actions.service';

/** What a host knows about one unit; the viewer and the live progress are added by {@link AcquisitionViewService}. */
export type AcquisitionFacts = Omit<AcquisitionInput, 'canGrab' | 'canManageQueue' | 'canMonitor' | 'canEditProfile' | 'interactive' | 'leaves' | 'now' | 'itemId'> & {
  mediaId: number;
  mediaType: MediaType;
  /** `item_groups.id` of the season. */
  groupId?: number | null;
  /** `items.id` of the episode, track or issue. */
  itemId?: number | null;
};

/** The keys a list item, a similar title or a recommendation carries for its card's acquisition icon. */
export type CardAcquisition = Pick<Media, 'id' | 'type' | 'monitored' | 'acquisition' | 'releaseDate' | 'inCinemas' | 'digitalRelease' | 'physicalRelease' | 'qualityProfile' | 'episodeStats'>;

/** What a card knows of a title: a series has its file once no monitored episode is missing. */
export function mediaAcquisitionFacts(m: CardAcquisition, anyFile: boolean): AcquisitionFacts {
  const stats = m.episodeStats;
  const dates = [m.releaseDate, m.inCinemas, m.digitalRelease, m.physicalRelease].filter((d) => !!d).sort();
  return {
    scope: 'title',
    mediaId: m.id,
    mediaType: m.type,
    hasFile: stats ? stats.downloadedEpisodes > 0 && !stats.missingMonitored : anyFile,
    monitored: m.monitored,
    unit: m.acquisition,
    airDate: dates[0] ?? null,
    profiled: videoProfiled(m),
  };
}

/** A video title carries its want's profile, known before its wants load; other kinds read their wants. */
export function videoProfiled(m: Pick<Media, 'type' | 'qualityProfile'>): boolean | undefined {
  return kindOf(m.type).families.includes('video') && m.qualityProfile !== undefined ? m.qualityProfile !== null : undefined;
}

/** The buttons the hosting page runs itself; every other one goes through `AcquisitionActionsService`. */
export const PAGE_ACQUISITION_ACTIONS: ReadonlySet<AcquisitionActionId> = new Set(['monitor', 'request', 'notify', 'approve', 'view_season', 'edit_profile']);

/** The one place an `AcquisitionInput` is assembled. */
export function acquisitionInput(facts: AcquisitionFacts, leaves: readonly DownloadLeaf[], perms: Pick<AcquisitionInput, 'canGrab' | 'canManageQueue' | 'canMonitor' | 'canEditProfile'>, interactive: boolean): AcquisitionInput {
  return { ...facts, itemId: facts.itemId ?? undefined, leaves, ...perms, interactive };
}

/** The in-flight leaves a unit reads: a flat media's own, a series' all of them (title) or its season's (season, episode). */
export function acquisitionLeaves(progress: MediaDownloadProgress | undefined, facts: AcquisitionFacts): DownloadLeaf[] {
  if (!progress) return [];
  if (!progress.seasons) return progress.leaves ?? [];
  const seasons = facts.scope !== 'title' && facts.seasonNumber != null ? [facts.seasonNumber] : undefined;
  return collectScopedLeaves(progress, seasons).map((s) => s.leaf);
}

/** What an action acts on. */
export function acquisitionActionContext(facts: AcquisitionFacts): AcquisitionActionContext {
  const level = facts.scope === 'title' || facts.scope === 'want' ? 'work' : facts.scope === 'season' ? 'group' : 'item';
  const base: AcquisitionBase = { mediaId: facts.mediaId, kind: facts.mediaType, level, groupId: facts.groupId ?? null, itemId: facts.itemId ?? null };
  return { base, seasonNumber: facts.seasonNumber, episodeNumber: facts.episodeNumber };
}

export function renderAcquisitionText(translate: TranslateService, t: AcquisitionText): string {
  return t.count === null ? translate.instant(t.key, t.params) : translatePlural(translate, t.key, t.count, t.params);
}

/** What a status is about, as its row names it: the pack of a season, an episode, else the kind of the title. */
export function acquisitionLabel(translate: TranslateService, f: AcquisitionFacts): string {
  if (f.scope === 'season') return translate.instant('acquisition.summary.season_pack', { season: f.seasonNumber });
  if (f.scope === 'episode') return translate.instant('acquisition.summary.episode', { season: f.seasonNumber, episode: f.episodeNumber });
  return translate.instant(kindOf(f.mediaType).requestLabelKey);
}

/** A label with a `count` param has `_one` / `_other` forms. */
export function renderAcquisitionAction(translate: TranslateService, a: AcquisitionAction): string {
  const count = a.params?.['count'];
  return typeof count === 'number' ? translatePlural(translate, a.labelKey, count, a.params) : translate.instant(a.labelKey, a.params);
}

export function acquisitionIcon(name: string) {
  return icons[name as keyof typeof icons] ?? icons.Info;
}

/** Reads the viewer's role, the TV and the live progress, then derives the view: the one entry point of every host.
 *  Call `describe` inside a `computed` or a template so it follows the progress and the language. */
@Injectable({ providedIn: 'root' })
export class AcquisitionViewService {
  private readonly auth = inject(AuthService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly tv = inject(TvService);
  private readonly downloads = inject(DownloadProgressService);
  private readonly format = inject(AcquisitionFormatService);
  private readonly translate = inject(TranslateService);
  private readonly wants = inject(WantsStore);

  /** Holds `media.grab`: release names, reasons, searches, releases, history. */
  canGrab(): boolean {
    return this.auth.hasPermission('media.grab');
  }

  /** Holds `queue.manage`: cancel, change release, retry and manual import. */
  canManageQueue(): boolean {
    return this.auth.hasPermission('queue.manage');
  }

  /** Holds the permission the monitor toggle of the menu needs. */
  canMonitor(): boolean {
    return this.auth.hasPermission('media.edit');
  }

  canEditProfile(): boolean {
    return this.auth.hasPermission('media.edit');
  }

  describe(facts: AcquisitionFacts): AcquisitionView {
    this.translate.currentLang();
    if (!this.serverVersion.supports(SERVER_SINCE.acquisitionStatus)) return HIDDEN_ACQUISITION_VIEW;
    const leaves = acquisitionLeaves(this.downloads.progress().get(facts.mediaId), facts);
    const profiled = facts.profiled ?? this.profiled(facts);
    return describeAcquisition(acquisitionInput({ ...facts, profiled }, leaves, { canGrab: this.canGrab(), canManageQueue: this.canManageQueue(), canMonitor: this.canMonitor(), canEditProfile: this.canEditProfile() }, !this.tv.isTv()), this.format.format);
  }

  /** From the title's wants once loaded (the detail page loads them); a book want reads its own. */
  private profiled(facts: AcquisitionFacts): boolean | undefined {
    const wants = this.wants.wantsOf(facts.mediaId);
    if (!wants.length) return undefined;
    const own = unitWant(facts.unit);
    if (!own) return acquirable(wants);
    const want = wants.find((w) => w.family === own.family && (w.language ?? null) === (own.language ?? null));
    return want ? want.qualityProfileId != null : undefined;
  }
}
