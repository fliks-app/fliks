import { Component, computed, inject, input, output, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { AcquisitionFormatService } from '../../../core/acquisition/acquisition-format';
import { AcquisitionViewService, renderAcquisitionText, type AcquisitionFacts } from '../../../core/acquisition/acquisition-view';
import {
  packWorth,
  worthSummary,
  type AcquisitionActionId,
  type AcquisitionFormat,
  type AcquisitionState,
  type AcquisitionView,
} from '../../utils/acquisition-status';
import { AcquisitionRowComponent, unitRow, type AcquisitionRow } from '../acquisition-row/acquisition-row';

/** Rows shown before "Show more". */
const MAX_ROWS = 7;

/** States a unit is on its way in: one row each, with its progress. */
const IN_FLIGHT: ReadonlySet<AcquisitionState> = new Set(['queued', 'downloading', 'stalled', 'importing']);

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

/** A series' card: one row per season pack or episode in flight, and one per season for its failing episodes. */
@Component({
  selector: 'app-acquisition-summary',
  imports: [AcquisitionRowComponent, TranslatePipe],
  templateUrl: './acquisition-summary.html',
  host: { class: 'block' },
})
export class AcquisitionSummaryComponent {
  private readonly translate = inject(TranslateService);
  private readonly views = inject(AcquisitionViewService);
  private readonly format = inject(AcquisitionFormatService);

  /** Season facts (scope `season`) and episode facts (scope `episode`) in display order. */
  readonly facts = input.required<readonly AcquisitionFacts[]>();
  readonly selected = output<AcquisitionSummarySelection>();
  /** A button the page runs itself. */
  readonly act = output<{ id: AcquisitionActionId }>();

  protected readonly expanded = signal(false);

  protected readonly rows = computed<SummaryRow[]>(() => {
    this.translate.currentLang();
    const fmt = this.format.format;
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
          out.push(this.unit(f, view, this.seasonLabel(f), fmt));
        }
      } else if (worthSummary(view) && !(view.viaPack && packRows.has(f.groupId))) {
        if (IN_FLIGHT.has(view.state)) out.push(this.unit(f, view, this.episodeLabel(f), fmt));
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
    for (const { view, episodes } of failing.values()) {
      if (view.state !== 'unprofiled') out.push(this.failing(view, episodes, seasons.get(episodes[0].groupId), missing));
    }
    // Season order, the specials last.
    const order = (r: SummaryRow) => r.target.seasonNumber || Number.MAX_SAFE_INTEGER;
    out.sort((a, b) => order(a) - order(b));
    return blocked ? [this.titleRow(blocked, fmt), ...out] : out;
  });

  protected readonly shown = computed(() => (this.expanded() ? this.rows() : this.rows().slice(0, MAX_ROWS)));
  protected readonly hidden = computed(() => Math.max(0, this.rows().length - MAX_ROWS));

  private unit(f: AcquisitionFacts, view: AcquisitionView, label: string, fmt: AcquisitionFormat): SummaryRow {
    const row = unitRow(`${f.groupId}:${f.itemId ?? ''}`, label, this.line(view), view, f, fmt);
    return { ...row, actions: row.actions.filter((a) => a.id !== 'view_season'), select: { seasonId: f.groupId!, episodeId: f.itemId ?? null } };
  }

  private titleRow(episode: AcquisitionFacts, fmt: AcquisitionFormat): SummaryRow {
    const target: AcquisitionFacts = { ...episode, scope: 'title', groupId: null, itemId: null, seasonNumber: undefined, episodeNumber: undefined, unit: null, parent: null };
    const view = this.views.describe(target);
    const detail = view.detail ? renderAcquisitionText(this.translate, view.detail) : '';
    return { ...unitRow('title', renderAcquisitionText(this.translate, view.title), detail, view, target, fmt), select: null };
  }

  /** A season's episodes failing alike: the bar is the share of the season on disk. One keeps its own buttons, several are searched as their season. */
  private failing(view: AcquisitionView, episodes: AcquisitionFacts[], season: AcquisitionFacts | undefined, missing: ReadonlyMap<number | null | undefined, number>): SummaryRow {
    const [first] = episodes;
    const group = episodes.length > 1 ? season : undefined;
    const total = first.seasonEpisodeCount ?? 0;
    const held = total - (missing.get(first.groupId) ?? 0);
    const short = view.short ? renderAcquisitionText(this.translate, view.short) : '';
    const list = this.translate.instant('acquisition.summary.episodes', { list: episodeRanges(episodes.map((e) => e.episodeNumber ?? 0)) });
    return {
      key: `${first.groupId}:${view.state}`,
      label: episodes.length === 1 ? this.episodeLabel(first) : this.seasonLabel(first),
      text: episodes.length === 1 ? this.line(view) : `${list} · ${short}`,
      view,
      bar: total ? Math.round((100 * held) / total) : null,
      value: `${held} / ${total}`,
      target: group ?? first,
      actions: (group ? this.views.describe(group) : view).actions.filter((a) => a.id !== 'view_season'),
      select: { seasonId: first.groupId!, episodeId: episodes.length === 1 ? (first.itemId ?? null) : null },
    };
  }

  private line(view: AcquisitionView): string {
    return view.line ? renderAcquisitionText(this.translate, view.line) : '';
  }

  private seasonLabel(f: AcquisitionFacts): string {
    return this.translate.instant('media_detail.season_number', { number: f.seasonNumber });
  }

  private episodeLabel(f: AcquisitionFacts): string {
    return this.translate.instant('acquisition.summary.episode', { season: f.seasonNumber, episode: f.episodeNumber });
  }
}
