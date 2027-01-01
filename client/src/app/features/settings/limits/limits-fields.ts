import { Component, computed, inject, input, output } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { EffectiveLimits, LimitKey, UserLimits } from '../../../core/services/api/roles-api.service';
import { LucideDynamicIcon } from '@lucide/angular';
import { SERVER_SINCE, ServerVersionService } from '../../../core/services/server-version.service';
import { icons } from '../../../shared/icons';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';

type FieldKind = 'int' | 'rate' | 'height' | 'age' | 'bool';

interface Field {
  key: LimitKey;
  kind: FieldKind;
  label: string;
}

const SECTIONS: { title: string; since?: keyof typeof SERVER_SINCE; fields: Field[] }[] = [
  {
    title: 'settings.limits.playback',
    fields: [
      { key: 'maxStreams', kind: 'int', label: 'settings.limits.max_streams' },
      { key: 'maxTranscodes', kind: 'int', label: 'settings.limits.max_transcodes' },
      { key: 'maxHeight', kind: 'height', label: 'settings.limits.max_height' },
      { key: 'maxBitrateKbps', kind: 'rate', label: 'settings.limits.max_bitrate' },
    ],
  },
  {
    title: 'settings.limits.content',
    fields: [
      { key: 'maxAge', kind: 'age', label: 'settings.limits.max_age' },
      { key: 'unratedVisible', kind: 'bool', label: 'settings.limits.unrated_visible' },
    ],
  },
  {
    title: 'settings.limits.downloads',
    fields: [
      { key: 'downloadsAllowed', kind: 'bool', label: 'settings.limits.downloads_allowed' },
      { key: 'downloadsConcurrent', kind: 'int', label: 'settings.limits.downloads_concurrent' },
      { key: 'downloadsPerPeriod', kind: 'int', label: 'settings.limits.downloads_per_period' },
      { key: 'downloadPeriodDays', kind: 'int', label: 'settings.limits.download_period_days' },
      { key: 'downloadRateKbps', kind: 'rate', label: 'settings.limits.download_rate' },
    ],
  },
  {
    title: 'settings.limits.sharing',
    since: 'shares',
    fields: [
      { key: 'shareMembers', kind: 'bool', label: 'settings.limits.share_members' },
      { key: 'sharePublic', kind: 'bool', label: 'settings.limits.share_public' },
    ],
  },
];

export const HEIGHTS = [2160, 1440, 1080, 720, 480];
export const AGES = [18, 16, 12, 7, 0];
/** Server value for an explicit "all ages", distinct from null (inherit). */
export const NO_AGE_LIMIT = 99;

/** The wire carries Kbps, the form Mb/s. */
export const kbpsToMbps = (kbps: number | null): number | null => (kbps == null ? null : kbps / 1000);
export const mbpsToKbps = (mbps: number | string | null): number | null => {
  if (mbps === null || mbps === '') return null;
  const n = Number(mbps);
  return Number.isFinite(n) ? Math.max(1, Math.round(n * 1000)) : null;
};

/** Edits a set of limits: the role's own values, or a user's overrides when `effective` is given. */
@Component({
  selector: 'app-limits-fields',
  imports: [TvSelectDirective, FormsModule, TranslatePipe, LucideDynamicIcon],
  templateUrl: './limits-fields.html',
})
export class LimitsFieldsComponent {
  private readonly translate = inject(TranslateService);
  private readonly serverVersion = inject(ServerVersionService);

  readonly limits = input.required<UserLimits>();
  /** Present on a user: fields then inherit from the role and show where the value comes from. */
  readonly effective = input<EffectiveLimits | null>(null);
  readonly limitsChange = output<UserLimits>();

  protected readonly icons = icons;
  protected readonly sections = computed(() => SECTIONS.filter((s) => !s.since || this.serverVersion.supports(SERVER_SINCE[s.since])));
  protected readonly heights = HEIGHTS;
  protected readonly ages = AGES;
  protected readonly noLimit = NO_AGE_LIMIT;
  protected readonly override = computed(() => this.effective() !== null);

  protected get(key: LimitKey): number | boolean | null {
    return this.limits()[key] ?? null;
  }

  protected set(key: LimitKey, value: number | boolean | null) {
    this.limitsChange.emit({ ...this.limits(), [key]: value });
  }

  protected num(field: Field): number | null {
    const v = this.get(field.key) as number | null;
    return field.kind === 'rate' ? kbpsToMbps(v) : v;
  }

  protected setNum(field: Field, raw: number | string | null) {
    if (field.kind === 'rate') return this.set(field.key, mbpsToKbps(raw));
    const n = raw === null || raw === '' ? null : Math.floor(Number(raw));
    this.set(field.key, n === null || !Number.isFinite(n) ? null : Math.max(1, n));
  }

  /** The value the server resolved for a field, with its source, e.g. `3 (role)`. */
  protected inherited(field: Field): string {
    const eff = this.effective();
    if (!eff) return this.translate.instant('settings.limits.unlimited');
    const v = eff[field.key] ?? null;
    const shown =
      field.kind === 'age' && (v === null || v === NO_AGE_LIMIT)
        ? this.translate.instant('settings.limits.all_ages')
        : v === null
          ? this.translate.instant('settings.limits.unlimited')
        : typeof v === 'boolean'
          ? this.translate.instant(v ? 'common.yes' : 'common.no')
          : field.kind === 'height'
            ? `${v}p`
            : field.kind === 'rate'
              ? `${kbpsToMbps(v)} Mb/s`
              : `${v}`;
    return this.translate.instant('settings.limits.inherited', {
      value: shown,
      source: this.translate.instant('settings.limits.source_' + eff.source[field.key]),
    });
  }
}
