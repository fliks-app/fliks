import { Injectable, inject } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { formatBytes } from '../utils/format-bytes';
import { formatRelativeTime } from '../utils/relative-time';
import type { AcquisitionFormat } from '../../shared/utils/acquisition-status';

const UNITS: [number, Intl.NumberFormatOptions['unit']][] = [
  [86400, 'day'],
  [3600, 'hour'],
  [60, 'minute'],
  [1, 'second'],
];

/** The localized formatters `describeAcquisition` needs, bound to the UI language. */
@Injectable({ providedIn: 'root' })
export class AcquisitionFormatService {
  private readonly translate = inject(TranslateService);

  /** Built on each read: the language can change while the page lives. */
  get format(): AcquisitionFormat {
    const lang = this.translate.currentLang() || 'en';
    const duration = (s: number) => {
      const [size, unit] = UNITS.find(([n]) => s >= n) ?? UNITS[3];
      const n = Math.round(s / size);
      try {
        return new Intl.NumberFormat(lang, { style: 'unit', unit, unitDisplay: 'short', maximumFractionDigits: 0 }).format(n);
      } catch {
        // Chromium 76 (Tizen 6.0) has no unit style.
        return this.translate.instant(`acquisition.duration_${unit}`, { n });
      }
    };
    return {
      when: (iso) => formatRelativeTime(iso, lang),
      date: (iso) => new Date(iso).toLocaleDateString(lang, { day: 'numeric', month: 'short' }),
      percent: (n) => new Intl.NumberFormat(lang, { style: 'percent', maximumFractionDigits: 0 }).format(n / 100),
      bytes: formatBytes,
      speed: (n) => `${formatBytes(n)}/s`,
      duration,
      left: (s) => this.translate.instant('acquisition.left', { eta: duration(s) }),
      reasons: (rejections) =>
        rejections
          .map((r) => {
            const key = `last_search.reason.${r.code}`;
            const label = this.translate.instant(key);
            return `${r.count} ${label === key ? this.translate.instant('last_search.reason_other') : label}`;
          })
          .join(', '),
    };
  }
}
