import { HttpErrorResponse } from '@angular/common/http';
import { Injectable, computed, effect, inject, linkedSignal, untracked } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import {
  LibraryState,
  LiveChannel,
  LiveTvApiService,
  Recording,
  RecordingOptions,
  RecordingRule,
} from './api/livetv-api.service';
import { AppResumeService } from './app-resume.service';
import { AuthService } from './auth.service';
import { ConfirmationService } from './confirmation.service';
import { LiveTvAvailabilityService } from './live-tv-availability.service';
import { SERVER_SINCE, ServerVersionService } from './server-version.service';
import { SseService } from './sse.service';
import { ToastService } from './toast.service';

const airingKey = (channelId: number | null, startsAt: string) => `${channelId}|${Date.parse(startsAt)}`;

const REFUSALS: Record<string, string> = {
  livetv_recording_no_library: 'liveTv.recordings.error_no_library',
  livetv_recording_restricted: 'liveTv.recordings.error_no_library',
  livetv_recording_no_access: 'liveTv.recordings.error_no_access',
};

/** The recordings and rules every live TV surface reads, kept current by `livetv.recordings.changed`. */
@Injectable({ providedIn: 'root' })
export class LiveTvRecordingsService {
  private readonly api = inject(LiveTvApiService);
  private readonly availability = inject(LiveTvAvailabilityService);
  private readonly serverVersion = inject(ServerVersionService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);

  readonly supported = computed(
    () => this.serverVersion.supports(SERVER_SINCE.liveTvRecordings) && !!this.availability.recording(),
  );
  readonly newFlag = computed(() => !!this.availability.recording()?.newFlag);

  private readonly auth = inject(AuthService);
  private readonly userId = computed(() => this.auth.user()?.id);
  /** Another account starts from nothing. */
  readonly items = linkedSignal<number | undefined, Recording[]>({ source: this.userId, computation: () => [] });
  readonly rules = linkedSignal<number | undefined, RecordingRule[]>({ source: this.userId, computation: () => [] });
  readonly loaded = linkedSignal({ source: this.userId, computation: () => false });
  /** The last read failed: empty lists then say nothing. */
  readonly failed = linkedSignal({ source: this.userId, computation: () => false });
  private seq = 0;

  /** Failed and cancelled ones leave the airing free to record again. */
  private readonly byAiring = computed(
    () =>
      new Map(
        this.items()
          .filter((r) => r.state !== 'failed' && r.state !== 'cancelled')
          .map((r) => [airingKey(r.channelId, r.startsAt), r]),
      ),
  );

  constructor() {
    inject(SseService)
      .on('livetv.recordings.changed')
      .subscribe(() => void this.load());
    // Whatever was emitted while the event stream was down.
    inject(AppResumeService).resume$.subscribe(() => void this.load());
    // The status can answer after the first surface asked.
    effect(() => {
      if (this.supported() && this.userId()) untracked(() => void this.load());
    });
  }

  recordingFor(channelId: number, startsAt: string): Recording | undefined {
    return this.byAiring().get(airingKey(channelId, startsAt));
  }

  /** What a record button shows: the caller's running or planned recording, else whether they already have it. */
  buttonFor(channel: LiveChannel, startsAt: string): { active?: Recording; recorded: boolean; disabled: boolean; label: string } {
    const found = this.recordingFor(channel.id, startsAt);
    const mine = found?.mine ? found : undefined;
    const active = mine && (mine.state === 'scheduled' || mine.state === 'recording') ? mine : undefined;
    const recorded = !!mine && !active;
    const blocked = !mine && this.libraryState(channel) !== 'ok';
    const state = active ? 'cancel' : recorded ? 'recorded' : blocked ? 'unavailable' : 'record';
    return { active, recorded, disabled: blocked || recorded, label: `liveTv.recordings.${state}` };
  }

  /** The caller's rule for this show, as far as the client can tell without the server's series key. */
  ruleFor(channelId: number, title: string): RecordingRule | undefined {
    return this.rules().find((r) => r.mine && r.title === title && (r.anyChannel || r.channelId === channelId));
  }

  /** Whether the library a recording of this channel lands in takes it; without a kind, either of the two will do. */
  libraryState(channel: LiveChannel, kind?: 'series' | 'movie'): LibraryState {
    const status = this.availability.recording();
    if (!status) return 'unset';
    if (channel.restricted) return status.restricted;
    if (kind) return status[kind];
    const states = [status.series, status.movie];
    return states.includes('ok') ? 'ok' : states.includes('unset') ? 'unset' : 'no_access';
  }

  async load(): Promise<void> {
    if (!this.supported()) return;
    const seq = ++this.seq;
    try {
      const [recordings, rules] = await Promise.all([this.api.listRecordings(), this.api.listRecordingRules()]);
      if (seq !== this.seq) return;
      this.items.set(recordings.items);
      this.rules.set(rules.items);
      this.failed.set(false);
    } catch {
      // the interceptor toasted; the lists stay as they were
      if (seq === this.seq) this.failed.set(true);
    } finally {
      if (seq === this.seq) this.loaded.set(true);
    }
  }

  async record(channelId: number, startsAt: string, options: RecordingOptions = {}): Promise<void> {
    await this.plan(async () => [await this.api.record(channelId, startsAt, options)]);
  }

  async recordSeries(channelId: number, startsAt: string, options: RecordingOptions = {}): Promise<void> {
    const planned = await this.plan(async () => (await this.api.createRecordingRule(channelId, startsAt, options)).upcoming);
    if (planned) this.toast.success(this.translate.instant('liveTv.recordings.series_set'));
  }

  /** True when every recording has a tuner; a new one can also take it from a later one already planned. */
  private async plan(call: () => Promise<Recording[]>): Promise<boolean> {
    let added: Recording[] = [];
    if (!(await this.refusable(async () => (added = await call())))) return false;
    const conflict = [...added, ...this.items()].some(
      ({ id, plan }) => plan?.status === 'conflict' && [id, ...plan.with.map((w) => w.id)].some((x) => added.some((a) => a.id === x)),
    );
    if (conflict) this.toast.warning(this.translate.instant('liveTv.recordings.conflict'));
    return !conflict;
  }

  /** Leaving a running one deletes what was recorded when nobody else asked for it. */
  async cancel(recording: Recording): Promise<void> {
    if (recording.state === 'recording' && recording.can.stop && !(await this.confirmDelete(recording.title))) return;
    await this.act(() => this.api.deleteRecording(recording.id));
  }

  /** A finished one only leaves the list, its file stays; a failed one loses its parts. */
  async remove(recording: Recording): Promise<void> {
    if (recording.state !== 'done' && !(await this.confirmDelete(recording.title))) return;
    await this.act(() => this.api.deleteRecording(recording.id));
  }

  stop(recording: Recording) {
    return this.act(() => this.api.stopRecording(recording.id));
  }

  retry(recording: Recording) {
    return this.act(() => this.api.retryRecording(recording.id));
  }

  setPadding(id: number, padding: Pick<RecordingOptions, 'padBefore' | 'padAfter'>) {
    return this.act(() => this.api.updateRecording(id, padding));
  }

  updateRule(id: number, options: RecordingOptions) {
    return this.act(() => this.api.updateRecordingRule(id, options));
  }

  /** Deleting a rule cancels what it is recording right now. */
  async deleteRule(id: number) {
    const rule = this.rules().find((r) => r.id === id);
    if (rule?.upcoming.some((r) => r.state === 'recording') && !(await this.confirmDelete(rule.title))) return false;
    return this.act(() => this.api.deleteRecordingRule(id));
  }

  private confirmDelete(title: string) {
    return this.confirmation.confirm({
      title: this.translate.instant('liveTv.recordings.delete_title'),
      message: title,
      confirmLabel: this.translate.instant('common.delete'),
      variant: 'danger',
    });
  }

  private async act(call: () => Promise<unknown>): Promise<boolean> {
    try {
      await call();
      return true;
    } catch {
      return false;
    } finally {
      await this.load();
    }
  }

  private refusable(call: () => Promise<unknown>): Promise<boolean> {
    return this.act(async () => {
      try {
        await call();
      } catch (err) {
        const code = err instanceof HttpErrorResponse ? (err.error as { code?: string } | null)?.code : undefined;
        this.toast.error(this.translate.instant(REFUSALS[code ?? ''] ?? 'liveTv.recordings.error_record'));
        throw err;
      }
    });
  }
}
