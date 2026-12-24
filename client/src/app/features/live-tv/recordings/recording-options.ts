import { Component, inject, input, model } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { RecordingOptions } from '../../../core/services/api/livetv-api.service';
import { LiveTvRecordingsService } from '../../../core/services/live-tv-recordings.service';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';

/** The details of a recording or of a series rule. An empty field keeps the default. */
@Component({
  selector: 'app-recording-options',
  imports: [FormsModule, TranslatePipe, TvSelectDirective],
  templateUrl: './recording-options.html',
})
export class RecordingOptionsComponent {
  protected readonly recordings = inject(LiveTvRecordingsService);
  readonly options = model<RecordingOptions>({});
  /** The type is fixed once a recording exists. */
  readonly type = input(true);
  /** Also shows the options only a series rule has. */
  readonly series = input(true);

  set(patch: RecordingOptions): void {
    this.options.update((o) => ({ ...o, ...patch }));
  }

  minutes(value: number | null): number | undefined {
    return value == null || value < 0 ? undefined : Math.trunc(value);
  }
}
