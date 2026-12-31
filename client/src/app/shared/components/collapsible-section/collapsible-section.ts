import { Component, OnInit, booleanAttribute, input, signal } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import { CollapseComponent } from '../collapse/collapse';

const LS_PREFIX = 'fliks.section.';

export function readSectionOpen(key: string, fallback: boolean): boolean {
  if (!key || typeof localStorage === 'undefined') return fallback;
  try {
    const stored = localStorage.getItem(LS_PREFIX + key);
    return stored === null ? fallback : stored === '1';
  } catch {
    return fallback;
  }
}

export function writeSectionOpen(key: string, open: boolean): void {
  if (!key || typeof localStorage === 'undefined') return;
  try {
    localStorage.setItem(LS_PREFIX + key, open ? '1' : '0');
  } catch {
    // Private browsing / quota: the fold still works, it just won't stick.
  }
}

/** Section with a fold/unfold header that animates to the content's height; a `persistKey` remembers the open state across pages and reloads. */
@Component({
  selector: 'app-collapsible-section',
  imports: [CollapseComponent, LucideDynamicIcon],
  templateUrl: './collapsible-section.html',
  host: { class: 'block' },
})
export class CollapsibleSectionComponent implements OnInit {
  protected readonly icons = icons;

  readonly heading = input.required<string>();
  /** localStorage suffix. Empty means the section reopens at its default. */
  readonly persistKey = input('');
  readonly defaultOpen = input(true);
  /** Heads a card: sized like a card title, the whole width of the card folds it. */
  readonly card = input(false, { transform: booleanAttribute });
  readonly count = input(0);

  protected readonly open = signal(false);

  ngOnInit() {
    this.open.set(readSectionOpen(this.persistKey(), this.defaultOpen()));
  }

  protected toggle() {
    const open = !this.open();
    this.open.set(open);
    writeSectionOpen(this.persistKey(), open);
  }
}
