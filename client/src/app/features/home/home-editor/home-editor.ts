import { Component, ElementRef, OnDestroy, OnInit, computed, inject, input, output } from '@angular/core';
import { moveItemInArray } from '@angular/cdk/drag-drop';
import { LucideDynamicIcon } from '@lucide/angular';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { DismissableStackService } from '../../../core/services/dismissable-stack.service';
import { HomeSectionKey, HomeSettingsService, ResolvedHomeSection } from '../../../core/services/home-settings.service';
import { DropdownMenuComponent } from '../../../shared/components/dropdown-menu';
import type { ReorderEvent } from '../../../shared/directives/keyboard-reorder.directive';
import { TvRowDirective } from '../../../shared/directives/tv-row.directive';
import { icons } from '../../../shared/icons';

export const ZONE_LABELS: Record<string, string> = {
  'hero-carousel': 'home_settings.section.hero_carousel',
  'watch-parties': 'home_settings.section.watch_parties',
  'received-recommendations': 'home_settings.section.received_recommendations',
  libraries: 'home_settings.section.libraries',
  'continue-watching': 'home_settings.section.continue_watching',
  queue: 'home_settings.section.queue',
  'recently-played': 'home_settings.section.recently_played',
  recommendations: 'home_settings.section.recommendations',
  likes: 'home_settings.section.likes',
  'recently-added': 'home_settings.section.recently_added',
  playlists: 'home_settings.section.playlists',
  'coming-soon': 'home_settings.section.coming_soon',
  'requests-recent': 'home_settings.section.requests_recent',
  'library-recent': 'home_settings.section_library_recent',
};

/** Arranges the zones of the home, saved as they change; its own buttons sit under the last one. */
@Component({
  selector: 'app-home-editor',
  imports: [TranslatePipe, LucideDynamicIcon, DropdownMenuComponent],
  templateUrl: './home-editor.html',
  hostDirectives: [TvRowDirective],
  host: { class: 'zones-bar' },
})
export class HomeEditorComponent implements OnInit, OnDestroy {
  protected readonly icons = icons;
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
  private readonly translate = inject(TranslateService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly dismissStack = inject(DismissableStackService);
  protected readonly home = inject(HomeSettingsService);

  readonly zones = input.required<ResolvedHomeSection[]>();
  /** With the zone that had the focus, if any. */
  readonly closed = output<HomeSectionKey | undefined>();

  /** Always drawn on top of the home, so it never moves. */
  private readonly hero = computed(() => this.zones().filter((z) => z.visible && z.type === 'hero-carousel'));
  private readonly rows = computed(() => this.zones().filter((z) => z.visible && z.type !== 'hero-carousel'));
  protected readonly hidden = computed(() => this.zones().filter((z) => !z.visible));

  protected readonly close = (): void =>
    this.closed.emit(document.activeElement?.closest<HTMLElement>('[data-home-zone]')?.dataset['homeZone'] as HomeSectionKey | undefined);

  ngOnInit(): void {
    this.dismissStack.push(this.close, () => this.host.isConnected);
  }

  ngOnDestroy(): void {
    this.dismissStack.remove(this.close);
  }

  protected label(zone: ResolvedHomeSection): string {
    return this.translate.instant(ZONE_LABELS[zone.type] ?? zone.type, { library: zone.libraryName });
  }

  move(e: ReorderEvent): void {
    const rows = [...this.rows()];
    moveItemInArray(rows, e.previousIndex, e.currentIndex);
    this.save([...this.hero(), ...rows], this.hidden());
  }

  hide(key: HomeSectionKey): void {
    const shown = [...this.hero(), ...this.rows()];
    const at = shown.findIndex((z) => z.key === key);
    const [zone] = shown.splice(at, 1);
    this.save(shown, [zone, ...this.hidden()]);
    this.focusZone((shown[at] ?? shown[at - 1])?.key);
  }

  protected show(zone: ResolvedHomeSection): void {
    const shown = [...this.hero(), ...this.rows()];
    this.save(zone.type === 'hero-carousel' ? [zone, ...shown] : [...shown, zone], this.hidden().filter((z) => z !== zone));
    this.focusZone(zone.key);
  }

  protected async reset(): Promise<void> {
    const confirmed = await this.confirmation.confirm({
      title: this.translate.instant('home_settings.reset_confirm_title'),
      message: this.translate.instant('home_settings.reset_confirm'),
      confirmLabel: this.translate.instant('home_settings.reset'),
      variant: 'danger',
    });
    if (confirmed) this.home.resetLayout();
  }

  /** Shown zones in order, then the hidden ones. */
  private save(shown: ResolvedHomeSection[], hidden: ResolvedHomeSection[]): void {
    this.home.setOrder([...shown.map((z) => ({ key: z.key, visible: true })), ...hidden.map((z) => ({ key: z.key, visible: false }))]);
  }

  /** After the render, and after a closing menu has handed the focus back to its opener. */
  private focusZone(key: HomeSectionKey | undefined): void {
    setTimeout(() => {
      const zone = document.querySelector(`[data-home-zone="${key}"]`);
      const target = zone?.querySelector<HTMLElement>('[cdkDragHandle]') ?? zone?.querySelector<HTMLElement>('.zone-hide') ?? this.host.querySelector('button');
      target?.focus({ preventScroll: true });
      (zone ?? target)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
    });
  }
}
