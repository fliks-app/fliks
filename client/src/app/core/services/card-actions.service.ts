import { DestroyRef, Injectable, computed, inject, signal } from '@angular/core';
import { TvService } from './tv.service';
import { isBackKey } from '../../features/player/player-keymap';

/** One row in the actions panel for a card: a translation key (preferred) or literal label, plus a callback. */
export interface CardAction {
  /** Translation key — resolved by the panel component. */
  labelKey?: string;
  /** Pre-translated label (used when no `labelKey` is provided). */
  label?: string;
  /** Lucide icon name, resolved against a curated whitelist; unknown names fall back to a generic glyph. */
  icon?: string;
  /** Optional tone applied to label + icon. */
  tone?: 'default' | 'danger' | 'warning' | 'success';
  /** Action invoked when the user activates this row. */
  run: () => void;
  /** Disabled rows render greyed out and can't be activated. */
  disabled?: boolean;
  /** Rows are grouped in declaration order and a rule is drawn wherever this
   *  changes. Any name works: it labels nothing, it only marks the boundary. */
  section?: string;
  /** Renders the row as a link instead of a button. `run` is ignored. */
  route?: string;
  /** Renders the row as a plain `<a href>` — for a file download, where the
   *  anchor's `download` must survive a lost `Content-Disposition`. */
  href?: string;
  download?: string;
  /** Rows nested under this one; the row becomes a disclosure instead of an
   *  action. Never empty — the resolver drops a group that has nothing left. */
  children?: CardAction[];
}

/** Brokers the card contextual-actions UX via `appCardActions`: TV remote menu key, mobile long-press (500 ms), no trigger on desktop.
 *  The global `<app-card-actions-panel>` shows them anchored on TV, as a bottom sheet on mobile. */
/** Dropdown placement: `card` centered below the anchor, `button` right-aligned below it, `card-top` overlaying it with top/right flush. */
export type CardActionsPlacement = 'card' | 'button' | 'card-top';

@Injectable({ providedIn: 'root' })
export class CardActionsService {
  private readonly tv = inject(TvService);

  /** Actions advertised by the currently active card, or null if none. */
  readonly actions = signal<CardAction[] | null>(null);
  /** DOM anchor used by the panel for positioning. */
  readonly anchor = signal<HTMLElement | null>(null);
  /** Placement strategy for the dropdown relative to its anchor. */
  readonly placement = signal<CardActionsPlacement>('card');
  /** Title shown at the top of the panel (typically the card title). */
  readonly title = signal<string>('');
  /** Poster/thumbnail shown in the panel header. Null = none. */
  readonly imageUrl = signal<string | null>(null);
  /** Aspect ratio of the header thumbnail — portrait posters (movie/series/
   *  season) vs landscape stills (episode) vs square covers (album). */
  readonly imageAspect = signal<'portrait' | 'landscape' | 'square'>('portrait');
  /** Secondary line under the title in the panel header (e.g. year). */
  readonly subtitle = signal<string>('');
  /** Whether the panel is currently open. */
  readonly open = signal(false);
  readonly hasActions = computed(() => (this.actions()?.length ?? 0) > 0);

  /** Reads the card's actions again as the panel opens: they can change after the card took focus. */
  private refresh: (() => CardAction[]) | null = null;

  constructor() {
    if (typeof window === 'undefined') return;
    // Gate on tv.isTv() inside the handler: the TvService signal can flip after this service is constructed.
    const onKey = (e: KeyboardEvent) => this.onTvKey(e);
    const onContextMenu = (e: Event) => {
      if (this.tv.isTv()) e.preventDefault();
    };
    window.addEventListener('keydown', onKey, { capture: true });
    window.addEventListener('contextmenu', onContextMenu, { capture: true });
    inject(DestroyRef).onDestroy(() => {
      window.removeEventListener('keydown', onKey, { capture: true });
      window.removeEventListener('contextmenu', onContextMenu, { capture: true });
    });
  }

  register(payload: {
    actions: CardAction[];
    anchor: HTMLElement;
    title?: string;
    imageUrl?: string | null;
    imageAspect?: 'portrait' | 'landscape' | 'square';
    subtitle?: string;
    placement?: CardActionsPlacement;
    refresh?: () => CardAction[];
  }) {
    this.refresh = payload.refresh ?? null;
    this.actions.set(payload.actions);
    this.anchor.set(payload.anchor);
    this.title.set(payload.title ?? '');
    this.imageUrl.set(payload.imageUrl ?? null);
    this.imageAspect.set(payload.imageAspect ?? 'portrait');
    this.subtitle.set(payload.subtitle ?? '');
    this.placement.set(payload.placement ?? 'card');
  }

  /** Clear only if the caller still owns the anchor: on a focus move the new card registers before the old one clears. */
  clear(anchor: HTMLElement) {
    if (this.anchor() === anchor && !this.open()) {
      this.refresh = null;
      this.actions.set(null);
      this.anchor.set(null);
      this.title.set('');
      this.imageUrl.set(null);
      this.imageAspect.set('portrait');
      this.subtitle.set('');
    }
  }

  show() {
    if (this.refresh) this.actions.set(this.refresh());
    if (this.hasActions()) this.open.set(true);
  }

  close() {
    this.open.set(false);
    queueMicrotask(() => this.anchor()?.focus());
  }

  private onTvKey(e: KeyboardEvent) {
    if (!this.tv.isTv()) return;
    // ContextMenu/Menu (82/93) is standard; remotes with a Bookmark key arrive as BrowserFavorites (keyCode 0).
    if (
      !this.open() &&
      (e.key === 'ContextMenu' ||
        e.key === 'BrowserFavorites' ||
        e.keyCode === 93 ||
        e.keyCode === 82)
    ) {
      if (!this.hasActions()) return;
      e.preventDefault();
      e.stopPropagation();
      this.show();
      return;
    }
    // Tizen's Return key (10009 / XF86Back) must close this popup rather than
    // reach the app-shell back handler, which would navigate away or exit.
    if (this.open() && (e.key === 'Escape' || e.key === 'Backspace' || isBackKey(e))) {
      e.preventDefault();
      e.stopPropagation();
      this.close();
    }
  }

}
