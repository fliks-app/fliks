import { Component, computed, inject, input, linkedSignal, output } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { LiveChannel, LiveProgram, RecordingOptions } from '../../../core/services/api/livetv-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { TvService } from '../../../core/services/tv.service';
import { LiveTvRecordingsService } from '../../../core/services/live-tv-recordings.service';
import { LocaleDatePipe } from '../../../core/pipes/locale-date.pipe';
import { ModalComponent } from '../../../shared/components/modal';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { TvRowDirective } from '../../../shared/directives/tv-row.directive';
import { icons } from '../../../shared/icons';
import { RecordingOptionsComponent } from './recording-options';
import { episodeLabel } from '../../../shared/utils/episode-label';

export interface ProgrammeSelection {
  channel: LiveChannel;
  program: LiveProgram;
}

/** A programme's details, with watch and record. Shared by the guide and the On now cards. */
@Component({
  selector: 'app-programme-sheet',
  imports: [
    ModalComponent,
    ModalHeaderComponent,
    RouterLink,
    TranslatePipe,
    LocaleDatePipe,
    TvRowDirective,
    RecordingOptionsComponent,
    LucideDynamicIcon,
  ],
  templateUrl: './programme-sheet.html',
})
export class ProgrammeSheetComponent {
  protected readonly icons = icons;
  protected readonly recordings = inject(LiveTvRecordingsService);
  protected readonly auth = inject(AuthService);
  protected readonly tv = inject(TvService);
  private readonly router = inject(Router);

  readonly selection = input<ProgrammeSelection | null>(null);
  readonly closed = output<void>();

  /** The caller's scheduled recording of this airing, whose padding the options change. */
  protected readonly editable = computed(() => {
    const s = this.selection();
    const found = s && this.recordings.recordingFor(s.channel.id, s.program.startsAt);
    return found?.mine && found.state === 'scheduled' && found.can.edit ? found : null;
  });

  protected readonly options = linkedSignal<string, RecordingOptions>({
    source: () => `${this.selection()?.channel.id}|${this.selection()?.program.startsAt}|${this.editable()?.id}`,
    computation: () => {
      const r = this.editable();
      return r ? { padBefore: r.padBefore, padAfter: r.padAfter } : {};
    },
  });
  protected readonly detailsOpen = linkedSignal({ source: this.selection, computation: () => false });
  protected readonly episodeLabel = episodeLabel;

  protected readonly view = computed(() => {
    const s = this.selection();
    if (!s) return null;
    const button = this.recordings.buttonFor(s.channel, s.program.startsAt);
    // Recording the series again would answer the existing rule and drop the options.
    const ruleId =
      this.recordings.recordingFor(s.channel.id, s.program.startsAt)?.ruleId ??
      this.recordings.ruleFor(s.channel.id, s.program.title)?.id;
    return {
      ...s,
      ...button,
      ruleId,
      /** Some button reads the options: record, record series or save. */
      hasOptions: !!this.editable() || (!button.active && !button.recorded) || !ruleId,
      over: Date.parse(s.program.endsAt) <= Date.now(),
      library: this.recordings.libraryState(s.channel, this.options().mediaType),
    };
  });

  watch(channelId: number): void {
    this.closed.emit();
    void this.router.navigate(['/watch-live', channelId]);
  }

  async savePadding(id: number): Promise<void> {
    const { padBefore, padAfter } = this.options();
    if (await this.recordings.setPadding(id, { padBefore, padAfter })) this.detailsOpen.set(false);
  }

  /** Series options belong to the rule, not to one airing. */
  record(s: ProgrammeSelection): void {
    const { mediaType, padBefore, padAfter } = this.options();
    void this.recordings.record(s.channel.id, s.program.startsAt, { mediaType, padBefore, padAfter });
  }

  recordSeries(s: ProgrammeSelection): void {
    void this.recordings.recordSeries(s.channel.id, s.program.startsAt, this.options());
  }
}
