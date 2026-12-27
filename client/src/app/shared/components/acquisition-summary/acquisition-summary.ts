import { Component, computed, inject, input, output, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { AcquisitionViewService, acquisitionLabel, renderAcquisitionText, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import {
  packWorth,
  worthSummary,
  type AcquisitionActionId,
  type AcquisitionState,
  type AcquisitionView,
} from '../../utils/acquisition-status';
import { AcquisitionRowComponent, openingClass, unitRow, type AcquisitionRow } from '../acquisition-row/acquisition-row';

/** Rows shown before "Show more". */
const MAX_ROWS = 7;

/** States a unit is on its way in: one row each, with its progress. */
const IN_FLIGHT: ReadonlySet<AcquisitionState> = new Set(['searching', 'queued', 'downloading', 'paused', 'stalled', 'importing']);

/** The unit a summary row stands for: its season, and its episode when it is one. */
export interface AcquisitionSummarySelection {
  seasonId: number;
  episodeId: number | null;
}

interface SummaryRow extends AcquisitionRow {
  /** Null on the title's row: it leads nowhere. */
  select: AcquisitionSummarySelection | null;
}

/** "5–10, 12": runs of consecutive numbers. */
export function episodeRanges(numbers: readonly number[]): string {
  const sorted = [...numbers].sort((a, b) => a - b);
  const runs: string[] = [];
  for (let i = 0; i < sorted.length; ) {
    let j = i;
    while (j + 1 < sorted.length && sorted[j + 1] === sorted[j] + 1) j++;
    runs.push(j > i ? `${sorted[i]}–${sorted[j]}` : `${sorted[i]}`);
    i = j + 1;
  }
  return runs.join(', ');
}

/** A series' card: one row per season pack or episode, and one for the episodes of a season failing alike. */
@Component({
  selector: 'app-acquisition-summary',
  imports: [AcquisitionRowComponent, TranslatePipe],
  templateUrl: './acquisition-summary.html',
  host: { class: 'block' },
})
export class AcquisitionSummaryComponent {
  private readonly translate = inject(TranslateService);
  private readonly views = inject(AcquisitionViewService);

  /** Season facts (scope `season`) and episode facts (scope `episode`) in display order. */
  readonly facts = input.required<readonly AcquisitionFacts[]>();
  readonly selected = output<AcquisitionSummarySelection>();
  /** A button the page runs itself. */
  readonly act = output<{ id: AcquisitionActionId }>();

  protected readonly expanded = signal(false);
  protected readonly opening = openingClass();

  protected readonly rows = computed<SummaryRow[]>(() => {
    this.translate.currentLang();
    const facts = this.facts();
    const seasons = new Map(facts.filter((f) => f.scope === 'season').map((f) => [f.groupId, f]));
    const missing = new Map<number | null | undefined, number>();
    const out: SummaryRow[] = [];
    const failing = new Map<string, { view: AcquisitionView; episodes: AcquisitionFacts[] }>();
    // Seasons come first in `facts`; an episode only echoing its season's pack row is left out.
    const packRows = new Set<number | null | undefined>();
    for (const f of facts) {
      if (f.scope === 'episode') missing.set(f.groupId, (missing.get(f.groupId) ?? 0) + 1);
      const view = this.views.describe(f);
      if (f.scope === 'season') {
        if (packWorth(view)) {
          packRows.add(f.groupId);
          out.push(this.unit(f, view));
        }
      } else if (worthSummary(view) && !(view.viaPack && packRows.has(f.groupId))) {
        // The search of a whole season is one row, not one per episode.
        if (IN_FLIGHT.has(view.state) && !view.viaPack) out.push(this.unit(f, view));
        else {
          const key = `${f.groupId}:${view.state}`;
          const group = failing.get(key) ?? { view, episodes: [] };
          group.episodes.push(f);
          failing.set(key, group);
        }
      }
    }
    // The profile is the title's: one row and its button stand for every season it holds back.
    const blocked = [...failing.values()].find((g) => g.view.state === 'unprofiled')?.episodes[0];
    // The first group of a season keeps one key: it changes state in place.
    const grouped = new Set<number | null | undefined>();
    for (const { view, episodes } of failing.values()) {
      const [first] = episodes;
      if (view.state === 'unprofiled') continue;
      if (episodes.length === 1) {
        out.push(this.unit(first, view));
        continue;
      }
      const key = `${first.groupId}:${grouped.has(first.groupId) ? view.state : 'episodes'}`;
      grouped.add(first.groupId);
      out.push(this.group(key, view, episodes, seasons.get(first.groupId) ?? first, missing));
    }
    // Season order, the specials last.
    const order = (r: SummaryRow) => r.target.seasonNumber || Number.MAX_SAFE_INTEGER;
    out.sort((a, b) => order(a) - order(b));
    return blocked ? [this.titleRow(blocked), ...out] : out;
  });

  protected readonly shown = computed(() => (this.expanded() ? this.rows() : this.rows().slice(0, MAX_ROWS)));
  protected readonly hidden = computed(() => Math.max(0, this.rows().length - MAX_ROWS));

  private unit(f: AcquisitionFacts, view: AcquisitionView): SummaryRow {
    const row = unitRow(`${f.groupId}:${f.itemId ?? ''}`, acquisitionLabel(this.translate, f), this.line(view), view, f);
    return { ...row, actions: row.actions.filter((a) => a.id !== 'view_season'), select: { seasonId: f.groupId!, episodeId: f.itemId ?? null } };
  }

  private titleRow(episode: AcquisitionFacts): SummaryRow {
    const target: AcquisitionFacts = { ...episode, scope: 'title', groupId: null, itemId: null, seasonNumber: undefined, episodeNumber: undefined, unit: null, parent: null };
    const view = this.views.describe(target);
    return { ...unitRow('title', acquisitionLabel(this.translate, target), this.line(view), view, target), select: null };
  }

  /** Episodes of a season in the same state, searched as their season: outside a search the bar is the share of the season on disk. */
  private group(key: string, view: AcquisitionView, episodes: AcquisitionFacts[], target: AcquisitionFacts, missing: ReadonlyMap<number | null | undefined, number>): SummaryRow {
    const [first] = episodes;
    const total = first.seasonEpisodeCount ?? 0;
    const held = total - (missing.get(first.groupId) ?? 0);
    const list = this.translate.instant('acquisition.summary.episodes', { list: episodeRanges(episodes.map((e) => e.episodeNumber ?? 0)) });
    return {
      key,
      label: this.translate.instant('media_detail.season_number', { number: first.seasonNumber }),
      text: `${list} · ${this.short(view)}`,
      view,
      bar: view.bar ?? (total ? Math.round((100 * held) / total) : null),
      value: view.bar === null && total ? `${held} / ${total}` : '',
      target,
      actions: this.views.describe(target).actions.filter((a) => a.id !== 'view_season'),
      select: { seasonId: first.groupId!, episodeId: null },
    };
  }

  private line(view: AcquisitionView): string {
    return view.line ? renderAcquisitionText(this.translate, view.line) : '';
  }

  private short(view: AcquisitionView): string {
    return view.short ? renderAcquisitionText(this.translate, view.short) : '';
  }
}
