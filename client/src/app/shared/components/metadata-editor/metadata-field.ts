import { Component, computed, input, signal } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import type { EditSection, FieldSpec } from './metadata-edit-section';
import { TvSelectDirective } from '../../directives/tv-select.directive';

/** One row of the Infos tab: label, source badge, lock button and the input of the field's type. */
@Component({
  selector: 'app-metadata-field',
  imports: [TvSelectDirective, TranslatePipe, LucideDynamicIcon],
  templateUrl: './metadata-field.html',
  host: { class: 'block min-w-0', '[class]': "spec().half ? '' : '@lg:col-span-2'" },
})
export class MetadataFieldComponent {
  protected readonly icons = icons;
  readonly section = input.required<EditSection>();
  readonly spec = input.required<FieldSpec>();
  /** Provider ids to the names the page credits them by. */
  readonly names = input<Record<string, string>>({});

  protected readonly dateKeys = ['releaseDate', 'inCinemas', 'digitalRelease', 'physicalRelease'];
  protected readonly draft = signal('');
  protected readonly value = computed(() => this.section().values()[this.spec().key]);
  protected readonly text = computed(() => (this.value() as string | number | null) ?? '');
  protected readonly chips = computed(() => (this.value() as string[]) ?? []);
  protected readonly dates = computed(() => (this.value() as Record<string, string>) ?? {});
  protected readonly locked = computed(() => this.section().isLocked(this.spec().key));
  protected readonly labelKey = computed(() => `metadata_editor.field.${this.spec().label ?? this.spec().key}`);
  /** `manual` once locked, else the provider that wrote the field. */
  protected readonly badge = computed(() => {
    if (this.locked()) return { key: 'metadata_editor.source.manual', name: null, cls: 'badge-warning' };
    const p = this.section().provider(this.spec().key);
    if (p === 'file') return { key: 'metadata_editor.source.file', name: null, cls: '' };
    return p ? { key: null, name: this.names()[p] ?? p, cls: 'badge-info' } : null;
  });

  protected setText(el: HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement): void {
    this.section().edit(this.spec().key, el.value);
  }

  protected setNumber(el: HTMLInputElement): void {
    this.section().edit(this.spec().key, el.value === '' || !Number.isFinite(el.valueAsNumber) ? null : el.valueAsNumber);
  }

  protected setDate(key: string, el: HTMLInputElement): void {
    this.section().edit(this.spec().key, { ...this.dates(), [key]: el.value });
  }

  protected addChip(el: HTMLInputElement): void {
    const v = el.value.replace(/,$/, '').trim();
    el.value = '';
    if (v && !this.chips().includes(v)) this.section().edit(this.spec().key, [...this.chips(), v]);
  }

  protected removeChip(chip: string): void {
    this.section().edit(this.spec().key, this.chips().filter((c) => c !== chip));
  }

  protected onChipKey(e: KeyboardEvent, el: HTMLInputElement): void {
    if (e.key === 'Enter' || e.key === ',') {
      e.preventDefault();
      this.addChip(el);
    } else if (e.key === 'Backspace' && !el.value && this.chips().length) {
      this.removeChip(this.chips()[this.chips().length - 1]);
    }
  }
}
