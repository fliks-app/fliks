import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { Recording, RecordingOptions, RecordingRule } from '../../../core/services/api/livetv-api.service';
import { LiveTvRecordingsService } from '../../../core/services/live-tv-recordings.service';
import { LocaleDatePipe } from '../../../core/pipes/locale-date.pipe';
import { TvRowDirective } from '../../../shared/directives/tv-row.directive';
import { TvSectionDirective } from '../../../shared/directives/tv-section.directive';
import { RecordingOptionsComponent } from './recording-options';
import { LoadFailedComponent } from '../../../shared/components/load-failed/load-failed';
import { episodeLabel } from '../../../shared/utils/episode-label';
import { mediaDetailLink } from '../../../core/media-kinds';
import { groupRecordings } from './group-recordings';

/** How much one press adds to the end of a running recording; the server caps a padding at 240. */
const EXTEND_MINUTES = 15;
const MAX_PAD = 240;

@Component({
  selector: 'app-live-tv-recordings',
  imports: [NgTemplateOutlet, RouterLink, TranslatePipe, LocaleDatePipe, TvRowDirective, TvSectionDirective, RecordingOptionsComponent, LoadFailedComponent],
  templateUrl: './recordings.html',
})
export class LiveTvRecordingsComponent implements OnInit {
  protected readonly recordings = inject(LiveTvRecordingsService);
  protected readonly episodeLabel = episodeLabel;
  protected readonly mediaDetailLink = mediaDetailLink;

  protected readonly groups = computed(() => groupRecordings(this.recordings.items()));
  protected readonly firstOver = computed(
    () => this.groups().find((g) => g.id === 'finished' || g.id === 'failed')?.id,
  );
  protected readonly isEmpty = computed(
    () => this.recordings.loaded() && this.groups().length === 0 && this.recordings.rules().length === 0,
  );

  /** The rule whose options are open, with the values being edited. */
  protected readonly editing = signal<number | null>(null);
  protected readonly draft = signal<RecordingOptions>({});

  ngOnInit(): void {
    void this.recordings.load();
  }

  canExtend(r: Recording): boolean {
    return r.state === 'recording' && r.can.edit && r.padAfter < MAX_PAD;
  }

  extend(r: Recording): void {
    void this.recordings.setPadding(r.id, { padAfter: Math.min(MAX_PAD, r.padAfter + EXTEND_MINUTES) });
  }

  edit(rule: RecordingRule): void {
    if (this.editing() === rule.id) {
      this.editing.set(null);
      return;
    }
    const { mediaType, padBefore, padAfter, anyChannel, newOnly, keepLast, deleteWatched } = rule;
    this.draft.set({ mediaType, padBefore, padAfter, anyChannel, newOnly, keepLast, deleteWatched });
    this.editing.set(rule.id);
  }

  /** A refused change puts the switch back: the rule it is bound to did not move. */
  async toggle(rule: RecordingRule, input: HTMLInputElement): Promise<void> {
    if (!(await this.recordings.updateRule(rule.id, { enabled: !rule.enabled }))) input.checked = rule.enabled;
  }

  async save(id: number): Promise<void> {
    if (await this.recordings.updateRule(id, this.draft())) this.editing.set(null);
  }
}
