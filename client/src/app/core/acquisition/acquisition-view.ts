import { Injectable, inject } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { icons } from '../../shared/icons';
import {
  describeAcquisition,
  type AcquisitionAction,
  type AcquisitionActionId,
  type AcquisitionInput,
  type AcquisitionText,
  type AcquisitionView,
} from '../../shared/utils/acquisition-status';
import { collectScopedLeaves } from '../../shared/utils/download-format';
import type { MediaType } from '../enums/media-type.enum';
import { translatePlural } from '../pipes/translate-plural.pipe';
import { AuthService } from '../services/auth.service';
import { DownloadProgressService, type DownloadLeaf, type MediaDownloadProgress } from '../services/download-progress.service';
import { TvService } from '../services/tv.service';
import type { AcquisitionBase } from './acquisition';
import { AcquisitionFormatService } from './acquisition-format';
import type { AcquisitionActionContext } from './acquisition-actions.service';

/** What a host knows about one unit; the viewer and the live progress are added by {@link AcquisitionViewService}. */
export type AcquisitionFacts = Omit<AcquisitionInput, 'admin' | 'interactive' | 'leaves' | 'now' | 'itemId'> & {
  mediaId: number;
  mediaType: MediaType;
  /** `item_groups.id` of the season. */
  groupId?: number | null;
  /** `items.id` of the episode, track or issue. */
  itemId?: number | null;
};

/** The buttons the hosting page runs itself; every other one goes through `AcquisitionActionsService`. */
export const PAGE_ACQUISITION_ACTIONS: ReadonlySet<AcquisitionActionId> = new Set(['monitor', 'request', 'notify', 'view_season', 'edit_profile']);

/** The one place an `AcquisitionInput` is assembled. */
export function acquisitionInput(facts: AcquisitionFacts, leaves: readonly DownloadLeaf[], admin: boolean, interactive: boolean): AcquisitionInput {
  return { ...facts, itemId: facts.itemId ?? undefined, leaves, admin, interactive };
}

/** The in-flight leaves a unit reads: a flat media's own, a series' all of them (title) or its season's (season, episode). */
export function acquisitionLeaves(progress: MediaDownloadProgress | undefined, facts: AcquisitionFacts): DownloadLeaf[] {
  if (!progress) return [];
  if (!progress.seasons) return progress.leaves ?? [];
  const seasons = facts.scope !== 'title' && facts.seasonNumber ? [facts.seasonNumber] : undefined;
  return collectScopedLeaves(progress, seasons).map((s) => s.leaf);
}

/** What an action acts on. */
export function acquisitionActionContext(facts: AcquisitionFacts): AcquisitionActionContext {
  const level = facts.scope === 'title' || facts.scope === 'want' ? 'work' : facts.scope === 'season' ? 'group' : 'item';
  const base: AcquisitionBase = { mediaId: facts.mediaId, kind: facts.mediaType, level, groupId: facts.groupId ?? null, itemId: facts.itemId ?? null };
  const transfers = [facts.unit?.transfer, facts.scope === 'episode' ? facts.season?.transfer : null].filter((t) => !!t);
  const transfer = transfers.sort((a, b) => Date.parse(b.at) - Date.parse(a.at))[0] ?? null;
  return { base, seasonNumber: facts.seasonNumber, episodeNumber: facts.episodeNumber, transfer };
}

export function renderAcquisitionText(translate: TranslateService, t: AcquisitionText): string {
  return t.count === null ? translate.instant(t.key, t.params) : translatePlural(translate, t.key, t.count, t.params);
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
  private readonly tv = inject(TvService);
  private readonly downloads = inject(DownloadProgressService);
  private readonly format = inject(AcquisitionFormatService);
  private readonly translate = inject(TranslateService);

  /** Holds `media.grab` or `queue.manage`: release names, reasons and the admin actions. */
  isAdmin(): boolean {
    return this.auth.hasPermission('media.grab') || this.auth.hasPermission('queue.manage');
  }

  describe(facts: AcquisitionFacts): AcquisitionView {
    this.translate.currentLang();
    const admin = this.isAdmin();
    const leaves = acquisitionLeaves(this.downloads.progress().get(facts.mediaId), facts);
    return describeAcquisition(acquisitionInput(facts, leaves, admin, !this.tv.isTv()), this.format.format);
  }
}
