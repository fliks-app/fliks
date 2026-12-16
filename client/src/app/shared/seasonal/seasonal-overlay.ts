import { Component, computed, inject, input, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { ToastService } from '../../core/services/toast.service';
import { Look, LOOKS, tile } from './particles';
import { SeasonId } from './seasons';

const BEAN_KEY = 'seasonal.bean';

/** Light holiday particles behind the page content, and on Epiphany a bean to find on the home page. */
@Component({
  selector: 'app-seasonal-overlay',
  imports: [TranslatePipe],
  templateUrl: './seasonal-overlay.html',
  styleUrl: './seasonal-overlay.css',
})
export class SeasonalOverlayComponent {
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  readonly season = input.required<SeasonId>();
  readonly home = input(false);

  protected readonly layers = computed(() => {
    const look = LOOKS[this.season()];
    // Far to near: smaller, sparser and slower, each group fading in after the previous one.
    const groups: [perMegapixel: number, scale: number, speed: number][] = [
      [30, 0.85, 6],
      [21, 1, 12],
      [12, 1.2, 21],
    ];
    // Wider than most screens, so a particle's repeat stays out of sight.
    const [width, height] = [1600, 1000];
    const layers = (l: Look, from: number) =>
      groups.slice(from).map(([perMegapixel, scale, speed], i) => ({
        width,
        height,
        image: tile(l, width, height, Math.round(perMegapixel * 1.6 * (l.density ?? 1)), scale),
        duration: (l.motion === 'swim' || l.motion === 'fly' ? width : height) / speed,
        sway: 7 + i * 2,
        twinkle: 2.5 + i * 0.9,
        delay: 0.2 + i * 0.6,
        motion: l.motion,
      }));
    return look.with ? [...layers(look, 0), ...layers(look.with, 1)] : layers(look, 0);
  });

  private readonly found = signal(
    localStorage.getItem(BEAN_KEY) === String(new Date().getFullYear()),
  );
  protected readonly bean = computed(
    () => this.season() === 'epiphany' && this.home() && !this.found(),
  );
  protected readonly beanAt = { top: 25 + Math.random() * 60, left: 8 + Math.random() * 84 };

  protected findBean(): void {
    localStorage.setItem(BEAN_KEY, String(new Date().getFullYear()));
    this.found.set(true);
    this.toast.success(this.translate.instant('seasonal.bean_found'));
  }
}
