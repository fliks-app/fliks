import { Component, OnInit, OnDestroy, inject, signal, computed, effect, viewChild, ElementRef } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { RouterLink, Router } from '@angular/router';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import {
  LiveTvApiService,
  LiveProgram,
  OnNowEntry,
  OnNowPage,
} from '../../core/services/api/livetv-api.service';
import { AuthService } from '../../core/services/auth.service';
import { ResolveUrlPipe } from '../../core/pipes/resolve-url.pipe';
import { LiveTvGroupLabelPipe } from '../../core/pipes/live-tv-group-label.pipe';
import { CachedSrcDirective } from '../../shared/directives/cached-src.directive';
import { MediaTabsDirective } from '../../shared/directives/media-tabs.directive';
import { TvSectionDirective } from '../../shared/directives/tv-section.directive';
import { TvRowDirective } from '../../shared/directives/tv-row.directive';
import { DefaultFocusDirective } from '../../shared/directives/default-focus.directive';
import { LiveTvGuideComponent } from './guide/guide';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { TvSelectDirective } from '../../shared/directives/tv-select.directive';
import { programmeProgressPercent } from './programme-progress';
import { CardActionsDirective } from '../../shared/directives/card-actions.directive';
import type { CardAction } from '../../core/services/card-actions.service';
import { LiveTvRecordingsService } from '../../core/services/live-tv-recordings.service';
import { ProgrammeSheetComponent, ProgrammeSelection } from './recordings/programme-sheet';
import { LiveTvRecordingsComponent } from './recordings/recordings';

interface OnNowGroup {
  groupName: string;
  items: OnNowEntry[];
}

/** Cards per fetch, matching the endpoint's own page-size cap. */
const PAGE_SIZE = 50;
/** Same debounce as the free-text search field elsewhere (search.ts). */
const QUERY_DEBOUNCE_MS = 350;

@Component({
  selector: 'app-live-tv',
  imports: [MediaTabsDirective, TvSelectDirective, 
    NgTemplateOutlet,
    RouterLink,
    FormsModule,
    TranslatePipe,
    ResolveUrlPipe,
    LiveTvGroupLabelPipe,
    CachedSrcDirective,
    TvSectionDirective,
    TvRowDirective,
    DefaultFocusDirective,
    LiveTvGuideComponent, LiveTvRecordingsComponent, ProgrammeSheetComponent, CardActionsDirective, LucideDynamicIcon],
  templateUrl: './live-tv.html',
})
export class LiveTvComponent implements OnInit, OnDestroy {
  protected readonly icons = icons;

  private readonly api = inject(LiveTvApiService);
  private readonly router = inject(Router);
  readonly auth = inject(AuthService);
  protected readonly recordings = inject(LiveTvRecordingsService);
  readonly selection = signal<ProgrammeSelection | null>(null);

  private readonly sentinel = viewChild<ElementRef<HTMLElement>>('sentinel');
  private observer?: IntersectionObserver;
  private loadSeq = 0;
  private refreshing = false;
  private queryDebounce: ReturnType<typeof setTimeout> | null = null;
  /** Ticks every minute so a finished "now" programme and its progress bar
   *  don't sit stale until the next unrelated reload. */
  private readonly clock = signal(Date.now());
  private clockTimer: ReturnType<typeof setInterval> | null = null;

  readonly tab = signal<'on-now' | 'guide' | 'recordings'>('on-now');
  readonly loading = signal(true);
  readonly loadingMore = signal(false);
  readonly loadError = signal(false);
  readonly entries = signal<OnNowEntry[]>([]);
  readonly page = signal(1);
  readonly total = signal(0);
  readonly query = signal('');
  readonly groupFilter = signal('');
  readonly groups = signal<string[]>([]);

  readonly hasMore = computed(() => this.entries().length < this.total());

  readonly favoriteEntries = computed(() => this.entries().filter((e) => e.channel.favorite));

  readonly groupedEntries = computed<OnNowGroup[]>(() => {
    const rest = this.entries().filter((e) => !e.channel.favorite);
    const map = new Map<string, OnNowEntry[]>();
    for (const e of rest) {
      const key = e.channel.groupName ?? '';
      if (!map.has(key)) map.set(key, []);
      map.get(key)!.push(e);
    }
    return [...map.entries()]
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(([groupName, items]) => ({ groupName, items }));
  });

  readonly isEmpty = computed(
    () => !this.loading() && !this.loadError() && this.entries().length === 0,
  );
  readonly hasFilters = computed(() => this.query().trim() !== '' || this.groupFilter() !== '');
  readonly noResults = computed(() => this.isEmpty() && this.hasFilters());

  readonly failedLogos = signal<ReadonlySet<number>>(new Set());

  onLogoError(channelId: number): void {
    this.failedLogos.update((s) => new Set(s).add(channelId));
  }

  showLogo(entry: OnNowEntry): boolean {
    return !!entry.channel.logoPath && !this.failedLogos().has(entry.channel.id);
  }

  ngOnInit(): void {
    void this.loadGroups();
    void this.load(true);
    this.clockTimer = setInterval(() => this.onClockTick(), 60_000);
  }

  ngOnDestroy(): void {
    this.observer?.disconnect();
    if (this.queryDebounce) clearTimeout(this.queryDebounce);
    if (this.clockTimer) clearInterval(this.clockTimer);
  }

  /** A programme that ended since the last fetch would otherwise sit "now"
   *  forever: refetch the loaded pages once any visible entry's programme has lapsed. */
  private onClockTick(): void {
    const now = Date.now();
    this.clock.set(now);
    const stale = this.entries().some((e) => e.now && new Date(e.now.endsAt).getTime() <= now);
    if (stale && !this.loading() && !this.loadingMore() && !this.refreshing) void this.refresh();
  }

  /** Refetches pages 1..page in place: the list keeps its length and the user keeps their place. */
  private async refresh(): Promise<void> {
    this.refreshing = true;
    const seq = ++this.loadSeq;
    try {
      const entries: OnNowEntry[] = [];
      let total = 0;
      for (let p = 1; p <= this.page(); p++) {
        const res = await this.api.getOnNow({
          page: p,
          pageSize: PAGE_SIZE,
          query: this.query().trim() || undefined,
          group: this.groupFilter() || undefined,
        });
        if (seq !== this.loadSeq) return;
        entries.push(...res.entries);
        total = res.total;
      }
      this.total.set(total);
      this.entries.set(entries);
    } catch {
      // the list stays as it was; the next tick tries again
    } finally {
      this.refreshing = false;
      // A sentinel still in view fires no event of its own: observe it again for the current state.
      const el = this.sentinel()?.nativeElement;
      if (el && this.observer) {
        this.observer.unobserve(el);
        this.observer.observe(el);
      }
    }
  }

  private readonly bindSentinel = effect(() => {
    const el = this.sentinel()?.nativeElement;
    this.observer?.disconnect();
    if (!el) return;
    this.observer = new IntersectionObserver(
      (observed) => {
        if (observed[0]?.isIntersecting) void this.load(false);
      },
      { rootMargin: '600px' },
    );
    this.observer.observe(el);
  });

  private async loadGroups(): Promise<void> {
    try {
      this.groups.set(await this.api.getChannelGroups());
    } catch {
      // filter dropdown stays empty; not fatal
    }
  }

  onQueryInput(value: string): void {
    this.query.set(value);
    if (this.queryDebounce) clearTimeout(this.queryDebounce);
    this.queryDebounce = setTimeout(() => void this.load(true), QUERY_DEBOUNCE_MS);
  }

  onGroupChange(value: string): void {
    this.groupFilter.set(value);
    void this.load(true);
  }

  async load(reset: boolean): Promise<void> {
    if (reset) {
      this.page.set(1);
      this.loadingMore.set(false); // a reset supersedes any pagination fetch in flight
      // The previous list stays on screen (see `applyPage`) until the new page
      // lands, so a reload never drops back to the loading skeleton.
    } else if (!this.hasMore() || this.loadingMore() || this.loading() || this.refreshing) {
      return;
    }
    const seq = ++this.loadSeq;
    const requestedPage = reset ? 1 : this.page() + 1;
    (reset ? this.loading : this.loadingMore).set(true);
    try {
      const res = await this.api.getOnNow({
        page: requestedPage,
        pageSize: PAGE_SIZE,
        query: this.query().trim() || undefined,
        group: this.groupFilter() || undefined,
      });
      if (seq !== this.loadSeq) return;
      if (!reset) this.page.set(requestedPage);
      this.applyPage(res, reset);
      this.loadError.set(false);
    } catch {
      if (seq !== this.loadSeq) return;
      if (reset) this.loadError.set(true);
      // A "load more" failure keeps what's already loaded and just stops the
      // sentinel from retrying; the global interceptor already toasted.
      else this.total.set(this.entries().length);
    } finally {
      if (seq === this.loadSeq) (reset ? this.loading : this.loadingMore).set(false);
    }
  }

  private applyPage(res: OnNowPage, reset: boolean): void {
    this.total.set(res.total);
    this.entries.update((cur) => (reset ? res.entries : [...cur, ...res.entries]));
  }

  async toggleFavorite(entry: OnNowEntry, event?: Event): Promise<void> {
    event?.stopPropagation();
    const next = !entry.channel.favorite;
    this.applyFavorite(entry.channel.id, next);
    try {
      await this.api.setPrefs(entry.channel.id, { favorite: next });
    } catch {
      this.applyFavorite(entry.channel.id, !next);
    }
  }

  private applyFavorite(channelId: number, favorite: boolean): void {
    this.entries.update((list) =>
      list.map((e) => (e.channel.id === channelId ? { ...e, channel: { ...e.channel, favorite } } : e)),
    );
  }

  /** One press records the current programme with the defaults, or takes it back. */
  toggleRecord(entry: OnNowEntry): void {
    if (!entry.now) return;
    const { active, recorded } = this.recordings.buttonFor(entry.channel.id, entry.now.startsAt);
    if (active) void this.recordings.cancel(active);
    else if (!recorded) void this.recordings.record(entry.channel.id, entry.now.startsAt);
  }

  openDetails(entry: OnNowEntry): void {
    if (entry.now) this.selection.set({ channel: entry.channel, program: entry.now });
  }

  /** The record button of a card, also its row in the actions panel. */
  recordButton(entry: OnNowEntry) {
    if (!entry.now || !this.recordings.supported()) return null;
    const { active, recorded } = this.recordings.buttonFor(entry.channel.id, entry.now.startsAt);
    const blocked = !active && !recorded && this.recordings.libraryState(entry.channel) !== 'ok';
    return {
      active: !!active,
      disabled: blocked || recorded,
      dot: !!active || recorded,
      label: `liveTv.recordings.${active ? 'cancel' : recorded ? 'recorded' : blocked ? 'unavailable' : 'record'}`,
    };
  }

  /** The TV remote's and the long press' way to the card's buttons, which the arrows cannot reach. */
  cardActions(entry: OnNowEntry): () => CardAction[] {
    return () => {
      const actions: CardAction[] = [];
      const record = this.recordButton(entry);
      if (record) {
        actions.push(
          { labelKey: record.label, icon: 'Circle', disabled: record.disabled, run: () => this.toggleRecord(entry) },
          { labelKey: 'liveTv.recordings.options', icon: 'EllipsisVertical', run: () => this.openDetails(entry) },
        );
      }
      actions.push({ labelKey: 'liveTv.toggle_favorite', icon: 'Star', run: () => void this.toggleFavorite(entry) });
      return actions;
    };
  }

  watch(entry: OnNowEntry): void {
    void this.router.navigate(['/watch-live', entry.channel.id]);
  }

  /** Reads the clock signal so the progress bar re-renders on every tick,
   *  not just when a fresh page of entries arrives. */
  progressPercent(program: LiveProgram | null | undefined): number {
    this.clock();
    return programmeProgressPercent(program);
  }

  initials(name: string): string {
    return name
      .split(/\s+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((w) => w[0])
      .join('')
      .toUpperCase();
  }
}
