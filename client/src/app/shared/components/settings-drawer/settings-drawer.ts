import { Component, computed, effect, inject, input, signal, untracked, OnInit, OnDestroy } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { toObservable, toSignal } from '@angular/core/rxjs-interop';
import { RouterOutlet, RouterLink, Router, NavigationEnd } from '@angular/router';
import { Title } from '@angular/platform-browser';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { Subscription, filter, map, of, switchMap } from 'rxjs';
import { LucideDynamicIcon, type LucideIconData } from '@lucide/angular';
import { icons } from '../../icons';
import { DOCK_HEIGHT, NavbarService } from '../../../core/services/navbar.service';
import { TvService } from '../../../core/services/tv.service';
import { SoftKeyboardService } from '../../../core/services/soft-keyboard.service';
import { armPageSlide } from '../../utils/page-slide';
import { BackgroundService } from '../../../core/services/background.service';
import { PageScrollerService } from '../../../core/services/page-scroller.service';
import { NavIconComponent } from '../../layout/nav-icon';

export interface SettingsNavItem {
  id: string;
  route: string;
  labelKey: string;
  /** A contribution's icon name, or icon data from `icons`. */
  icon?: string | LucideIconData;
}

export interface SettingsNavSection {
  id: string;
  /** Titled sections get a separator and a heading; translated, falling back to the literal string. */
  label?: string;
  /** Shown where the section is a single row of the phone list. */
  icon?: SettingsNavItem['icon'];
  items: readonly SettingsNavItem[];
}

/** A row of the list: a page, or a section standing for its `items`. */
interface SettingsRow extends SettingsNavItem {
  items?: readonly SettingsNavItem[];
}

interface SettingsGroup {
  id: string;
  label?: string;
  rows: readonly SettingsRow[];
}

/** A dock entry, lit on its own page and on those reached from it. */
export interface SettingsTab extends SettingsNavItem {
  inner?: readonly string[];
}

/** The longest route prefixing the path wins, so a nested page lights its own entry rather than its parent's. */
export function activeNavItem(sections: readonly SettingsNavSection[], url: string): SettingsNavItem | null {
  const path = url.split(/[?#]/)[0];
  let best: SettingsNavItem | null = null;
  for (const item of sections.flatMap((s) => s.items)) {
    if (path !== item.route && !path.startsWith(`${item.route}/`)) continue;
    if (!best || item.route.length > best.route.length) best = item;
  }
  return best;
}

/** The layout of the settings areas (account, app, admin). From `lg` their sections are a pinned sidebar; below it they are
 *  a page of their own, `list`, that the pages stack on, with an optional tab dock for the pages used daily. */
@Component({
  selector: 'app-settings-drawer',
  imports: [NgTemplateOutlet, RouterOutlet, RouterLink, TranslatePipe, LucideDynamicIcon, NavIconComponent],
  templateUrl: './settings-drawer.html',
})
export class SettingsDrawerComponent implements OnInit, OnDestroy {
  protected readonly icons = icons;

  private readonly navbar = inject(NavbarService);
  private readonly keyboard = inject(SoftKeyboardService);
  private readonly router = inject(Router);
  private readonly titleService = inject(Title);
  private readonly translate = inject(TranslateService);
  private readonly pageScroller = inject(PageScrollerService);
  protected readonly background = inject(BackgroundService);
  protected readonly tv = inject(TvService);

  /** Layout name, shown in the header and used as the tab-title suffix. */
  readonly title = input.required<string>();
  readonly icon = input.required<LucideIconData>();
  readonly sections = input.required<readonly SettingsNavSection[]>();
  /** URL of the list, which the pages go back to. */
  readonly list = input.required<string>();
  /** The dock's entries below `lg`; the one on `list` also covers every page that has no tab. */
  readonly tabs = input<readonly SettingsTab[]>([]);
  /** Below `lg`, each titled section is one row opening its pages, rather than a group of them. */
  readonly folded = input(false);

  protected readonly pinned = this.navbar.isLargeScreen;

  readonly navbarHidden = signal(false);

  private readonly url = toSignal(
    this.router.events.pipe(
      filter((e): e is NavigationEnd => e instanceof NavigationEnd),
      map((e) => e.urlAfterRedirects),
    ),
    { initialValue: this.router.url },
  );
  protected readonly active = computed(() => activeNavItem(this.sections(), this.url()));

  private readonly path = computed(() => this.url().split(/[?#]/)[0]);
  private readonly sectionBase = computed(() => `${this.list()}/section/`);
  /** The section open on its own page of the list. */
  protected readonly section = computed(() => this.sections().find((s) => this.sectionRoute(s) === this.path()) ?? null);
  /** The URL is the list's: a wide screen has no page to show for it. */
  private readonly atList = computed(() => this.path() === this.list() || this.path().startsWith(this.sectionBase()));
  protected readonly onList = computed(() => !this.pinned() && this.atList());

  protected readonly groups = computed<readonly SettingsGroup[]>(() => {
    if (!this.folded()) return this.sections().map((s) => ({ id: s.id, label: s.label, rows: s.items }));
    const tabbed = new Set(this.tabs().flatMap((t) => [t.route, ...(t.inner ?? [])]));
    const untabbed = (s: SettingsNavSection) => s.items.filter((i) => !tabbed.has(i.route));
    const open = this.section();
    if (open) return [{ id: open.id, rows: untabbed(open) }];
    const rows = this.sections().flatMap((s): SettingsRow[] => {
      const items = untabbed(s);
      if (!s.label) return items;
      if (items.length === 1) return [{ ...items[0], icon: items[0].icon ?? s.icon }];
      return items.length ? [{ id: s.id, route: this.sectionRoute(s), labelKey: s.label, icon: s.icon, items }] : [];
    });
    return rows.length ? [{ id: 'all', rows }] : [];
  });

  /** The page is an entry of the list: the phone bar carries its name, in place of its own heading. */
  protected readonly namedInBar = computed(() => !this.pinned() && this.active()?.route === this.path());
  protected readonly barTitle = computed(() => this.section()?.label ?? (this.namedInBar() ? this.active()!.labelKey : this.title()));

  /** Phone margins; a page named in the bar hides its heading (a changelog's have no class) and the wrapper left empty. */
  protected readonly phoneClass = computed(
    () => 'p-4 [--card-p:1rem] [&_.divider]:h-px' + (this.namedInBar() ? ' [&_h1[class]]:sr-only [&_div:has(>h1:only-child)]:contents' : ''),
  );

  protected readonly activeTab = computed(
    () => this.tabs().find((t) => t.route === this.path() || t.inner?.includes(this.path())) ?? this.tabs().find((t) => t.route === this.list()) ?? null,
  );
  protected readonly onTab = computed(() => this.tabs().some((t) => t.route === this.path()));
  /** Off while typing: it would ride up over the results with the keyboard. */
  protected readonly dockShown = computed(() => !this.pinned() && this.tabs().length > 0 && !this.keyboard.open());

  /** Widened while on the list (a tablet turned): the route picks the first page again. */
  private readonly pinnedEffect = effect(() => {
    if (!this.pinned() || !this.atList()) return;
    untracked(() => {
      this.navbar.markAsBackNavigation();
      void this.router.navigateByUrl(this.url(), { onSameUrlNavigation: 'reload', replaceUrl: true });
    });
  });

  /** Read by the page, the toasts and the sticky bars, as the main layout publishes it. */
  private readonly chromeEffect = effect(() => {
    const root = document.documentElement.style;
    if (this.dockShown()) root.setProperty('--chrome-bottom-total', `calc(${DOCK_HEIGHT} + 1rem)`);
    else root.removeProperty('--chrome-bottom-total');
  });

  private readonly activePage = toSignal(
    toObservable(this.active).pipe(switchMap((item) => (item ? this.translate.stream(item.labelKey) : of('')))),
    { initialValue: '' },
  );

  /** These shells sit outside the LayoutComponent that owns document.title, which would keep the previous page's. */
  private readonly titleEffect = effect(() => {
    const page = this.activePage();
    const layout = this.title();
    this.titleService.setTitle(page ? `${page} | ${layout}` : layout);
  });

  private lastScrollY = 0;
  private scrollSub?: Subscription;
  private readonly onScroll = () => {
    const y = this.pageScroller.offset();
    if (Math.abs(y - this.lastScrollY) < 10) return;
    this.navbarHidden.set(y > this.lastScrollY && y > 56);
    this.lastScrollY = y;
  };

  ngOnInit() {
    this.scrollSub = this.pageScroller.changes().subscribe(this.onScroll);
  }

  ngOnDestroy() {
    this.scrollSub?.unsubscribe();
    document.documentElement.style.removeProperty('--chrome-bottom-total');
  }

  protected goBack() {
    this.navbar.goBack([this.atList() && !this.section() ? '/' : (this.activeTab()?.route ?? this.list())]);
  }

  protected readonly armPageSlide = armPageSlide;

  protected isName(icon: SettingsNavItem['icon']): icon is string {
    return typeof icon === 'string';
  }

  private sectionRoute(section: SettingsNavSection): string {
    return this.sectionBase() + section.id.replace(/\W+/g, '-');
  }
}
